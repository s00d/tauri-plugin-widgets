import { existsSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { defineCommand, runMain } from "citty";
import { initUnified } from "./commands/init.js";
import { initMacos } from "./commands/init-macos.js";
import { initIos } from "./commands/init-ios.js";
import { initWindows } from "./commands/init-windows.js";
import { initAndroid } from "./commands/init-android.js";
import { signing } from "./commands/signing.js";
import { doctor } from "./commands/doctor.js";
import { previewCmd } from "./commands/preview.js";
import { validateCmd } from "./commands/validate.js";
import { traceCmd } from "./commands/trace.js";
import { cleanCmd } from "./commands/clean.js";
import { toolsCmd } from "./commands/tools.js";
import { controlsCmd } from "./commands/controls.js";
import { pluginRoot } from "./lib/paths.js";

function packageVersion(): string {
  try {
    const pkg = JSON.parse(
      readFileSync(join(pluginRoot(), "package.json"), "utf8"),
    ) as { version?: string };
    return typeof pkg.version === "string" ? pkg.version : "0.0.0";
  } catch {
    return "0.0.0";
  }
}

const main = defineCommand({
  meta: {
    name: "tauri-widgets",
    version: packageVersion(),
    description:
      "CLI for tauri-plugin-widgets: consumer commands (init, doctor, preview, …) plus `tools` for maintainer stands.",
  },
  subCommands: {
    init: initUnified,
    "init-macos": initMacos,
    "init-ios": initIos,
    "init-windows": initWindows,
    "init-android": initAndroid,
    signing,
    doctor,
    preview: previewCmd,
    validate: validateCmd,
    trace: traceCmd,
    clean: cleanCmd,
    tools: toolsCmd,
    controls: controlsCmd,
  },
});

// Run from src-tauri/ works like from the project root (every path below is root-relative).
if (basename(process.cwd()) === "src-tauri" && existsSync("tauri.conf.json")) process.chdir("..");

runMain(main);
