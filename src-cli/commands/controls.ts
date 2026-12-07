import { defineCommand } from "citty";
import { effectiveAppGroup, readPlatformConf, readTauriConf } from "../lib/tauri-conf.js";
import { MANIFEST_FILE, syncControls } from "../lib/controls.js";
import { dryRunArg, setDryRun } from "../lib/writer.js";

/** Validate the controls manifest and write what it generates; `false` on a bad manifest. */
export function controlsAction(cwd = process.cwd()): boolean {
  const conf = readTauriConf(cwd);
  try {
    // Each Apple extension reads its own platform's group (macOS: often <TEAMID>.<id>).
    const groups = {
      ios: effectiveAppGroup(conf, conf ? readPlatformConf(conf, "ios") : undefined),
      macos: effectiveAppGroup(conf, conf ? readPlatformConf(conf, "macos") : undefined),
    };
    const r = syncControls(cwd, conf, groups);
    if (!r.found) {
      console.log(`  no ${MANIFEST_FILE} — no controls or static quick actions`);
      return true;
    }
    for (const w of r.wrote) console.log(`  ✓ ${w}`);
    if (r.wrote.some((w) => w.endsWith(".swift"))) {
      console.log("  Add `TauriControls()` to the widget extension's @main WidgetBundle (iOS 18+ / macOS 26+ / watchOS 26+).");
    }
    return true;
  } catch (e) {
    console.error(`ERROR: ${(e as Error).message}`);
    return false;
  }
}

export const controlsCmd = defineCommand({
  meta: {
    name: "controls",
    description: `Apply ${MANIFEST_FILE}: tauri.conf.json, TauriControls.generated.swift, Info.ios.plist, Android tile labels`,
  },
  args: { ...dryRunArg },
  run({ args }) {
    setDryRun(args["dry-run"]);
    if (!controlsAction()) process.exitCode = 1;
  },
});
