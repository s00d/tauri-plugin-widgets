import { defineCommand } from "citty";
import { randomUUID } from "node:crypto";
import { existsSync, readdirSync } from "node:fs";
import { join, resolve } from "node:path";
import { pluginRoot } from "../lib/paths.js";
import { detectTauriIdentifier, readTauriConf } from "../lib/tauri-conf.js";
import { windowsDevCertScript } from "../lib/signing.js";
import { xmlEscapePlist } from "../lib/entitlements.js";
import { boardCards, detectWindowsPublisher } from "../lib/windows.js";
import { copyTemplate, initialArg, readInitialFlag } from "../lib/templates.js";
import { copyFile, dryRunArg, setDryRun, writeFile } from "../lib/writer.js";

export interface InitWindowsOptions {
  displayName?: string;
  packageName?: string;
  clsid?: string;
  dir: string;
  force: boolean;
  /** Bundled default config: its Widgets Board card goes to `WidgetProvider/initial-cards.json`. */
  initial?: string;
}

export function initWindowsAction(opts: InitWindowsOptions): void {
  const cwd = process.cwd();
  const conf = readTauriConf(cwd);
  const initial = readInitialFlag(opts.initial, ["windows"]);
  let cards: Record<string, unknown> | undefined;
  const widgets = initial ? JSON.parse(initial).widgets : {};
  // Windows has no Live Activities: an activities-only bundle adds nothing here.
  if (Object.keys(widgets).length) {
    try {
      cards = boardCards(widgets, cwd);
    } catch (e) {
      console.error(`ERROR: --initial ${opts.initial}: ${(e as Error).message}`);
      process.exit(1);
    }
  }

  let packageName = opts.packageName;
  let displayName = opts.displayName;
  let clsid = opts.clsid;

  if (!packageName) {
    const identifier = conf ? detectTauriIdentifier(conf) : null;
    if (identifier) {
      const parts = identifier.split(".");
      packageName = parts[parts.length - 1] || "TauriApp";
      console.log(`  Auto-detected package-name: ${packageName}`);
    } else {
      packageName = "TauriApp";
      console.log(`  Using default package-name: ${packageName}`);
    }
  }

  if (!displayName) {
    displayName = conf?.data?.productName || packageName;
    console.log(`  Using display-name: ${displayName}`);
  }

  // Both go verbatim into the csproj, Provider.cs and the manifest: no markup, no quotes.
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(packageName)) {
    console.error(`ERROR: --package-name "${packageName}": use letters, digits, '.', '-' or '_'`);
    process.exit(1);
  }
  if (!clsid) {
    clsid = randomUUID();
    console.log(`  Generated CLSID: ${clsid}`);
  } else {
    clsid = String(clsid).replace(/^\{(.*)\}$/, "$1").toLowerCase();
    if (!/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(clsid)) {
      console.error(`ERROR: --clsid "${opts.clsid}" is not a GUID (xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx)`);
      process.exit(1);
    }
  }

  const widgetDir = resolve(cwd, opts.dir);
  const templateDir = join(pluginRoot(), "templates", "windows-widget");

  if (existsSync(widgetDir) && !opts.force) {
    console.error(`ERROR: ${opts.dir} already exists. Use --force to overwrite.`);
    process.exit(1);
  }

  const extensionId = `${packageName}.Widgets`;
  const definitionId = `${packageName}.Widget`;

  const replacements = {
    "{{WIDGET_PROVIDER_CLSID}}": clsid,
    "{{WIDGET_DISPLAY_NAME}}": displayName,
    "{{PACKAGE_NAME}}": packageName,
    "{{WIDGET_EXTENSION_ID}}": extensionId,
    "{{WIDGET_DEFINITION_ID}}": definitionId,
  };

  console.log(`\nCreating Windows widget provider in ${opts.dir}...\n`);

  // Every source of the provider (BoardHelper.cs and WidgetCodec.cs included), and its project.
  const providerFiles = readdirSync(join(templateDir, "WidgetProvider"))
    .filter((n) => n.endsWith(".cs") || n === "WidgetProvider.csproj")
    .sort();
  for (const name of providerFiles) {
    copyTemplate(join(templateDir, "WidgetProvider", name), join(widgetDir, "WidgetProvider", name), replacements);
    console.log(`  Created WidgetProvider/${name}`);
  }

  for (const name of ["Program.cs", "PreviewHost.csproj"]) {
    copyTemplate(join(templateDir, "PreviewHost", name), join(widgetDir, "PreviewHost", name), replacements);
    console.log(`  Created PreviewHost/${name}`);
  }

  if (cards) {
    // Before the csproj is built: it copies the file next to the provider exe when present.
    writeFile(join(widgetDir, "WidgetProvider", "initial-cards.json"), JSON.stringify({ cards }, null, 2) + "\n");
    console.log("  Created WidgetProvider/initial-cards.json (bundled default)");
  }

  const logoSrc = join(templateDir, "Assets", "StoreLogo.png");
  if (existsSync(logoSrc)) {
    copyFile(logoSrc, join(widgetDir, "Assets", "StoreLogo.png"));
    console.log("  Created Assets/StoreLogo.png");
  }

  // XML attribute values: a display name like "Tom & Jerry" must not break the manifest.
  const xmlReplacements = Object.fromEntries(Object.entries(replacements).map(([k, v]) => [k, xmlEscapePlist(v)]));
  copyTemplate(
    join(templateDir, "Package.appxmanifest.fragment.xml"),
    join(widgetDir, "Package.appxmanifest.fragment.xml"),
    xmlReplacements,
  );
  console.log("  Created Package.appxmanifest.fragment.xml");

  copyTemplate(join(templateDir, "README.md"), join(widgetDir, "README.md"), replacements);
  console.log("  Created README.md");

  const { publisher } = detectWindowsPublisher(cwd);
  writeFile(join(widgetDir, "DevCert.ps1"), windowsDevCertScript(publisher));
  console.log(`  Created DevCert.ps1 (Publisher=${publisher})`);

  writeFile(join(widgetDir, ".gitignore"), "bin/\nobj/\n*.user\n.vs/\nAppPackages/\nBundleArtifacts/\ndev.pfx\n");
  console.log("  Created .gitignore");

  console.log(`
Done! Next steps:

  1. Merge Package.appxmanifest.fragment.xml into your MSIX Package.appxmanifest
     (add xmlns:com and xmlns:uap3 if missing). Copy Assets/StoreLogo.png into the package.
     Set Identity Publisher — then regenerate cert:
     npx tauri-widgets signing --dev-cert

  2. Point the provider at the Rust host store:
     set TAURI_WIDGETS_DATA to the directory that contains widget_data.json

  3. Build smoke (no VS Appx tools):
     dotnet build ${opts.dir}/WidgetProvider/WidgetProvider.csproj -c Release -p:Smoke=true

  4. Full provider (after VS Build Tools / WinAppSDK):
     dotnet build ${opts.dir}/WidgetProvider/WidgetProvider.csproj -c Release -p:Smoke=false

  5. Pack / sideload helpers (from plugin repo / UTM):
     just win-pack && just win-sideload

  6. Dev certificate (elevated PowerShell on Windows):
     powershell -ExecutionPolicy Bypass -File ${opts.dir}/DevCert.ps1

  Display name: ${displayName}
  Package name: ${packageName}
  CLSID:        ${clsid}
`);
}

export const initWindows = defineCommand({
  meta: {
    name: "init-windows",
    description: "Initialize Windows Widgets Board provider (C# Adaptive Cards) in src-tauri/windows-widget/",
  },
  args: {
    "display-name": {
      type: "string",
      description: "Widget display name shown on Widgets Board",
    },
    "package-name": {
      type: "string",
      description: "Assembly / package name stem (e.g. MyApp). Auto-detected from tauri.conf.json if omitted.",
    },
    clsid: {
      type: "string",
      description: "COM CLSID for IWidgetProvider (GUID). Generated if omitted.",
    },
    dir: {
      type: "string",
      description: "Target directory (default: src-tauri/windows-widget)",
      default: "src-tauri/windows-widget",
    },
    force: {
      type: "boolean",
      description: "Overwrite existing files",
      default: false,
    },
    ...initialArg,
    ...dryRunArg,
  },
  run({ args }) {
    setDryRun(args["dry-run"]);
    initWindowsAction({
      initial: args.initial,
      displayName: args["display-name"],
      packageName: args["package-name"],
      clsid: args.clsid,
      dir: args.dir,
      force: args.force,
    });
  },
});
