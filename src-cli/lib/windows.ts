import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

export interface WindowsPublisher {
  publisher: string;
  path: string | null;
}

export function detectWindowsPublisher(cwd: string): WindowsPublisher {
  const candidates = [
    join(cwd, "src-tauri", "windows-widget", "Package.appxmanifest"),
    join(cwd, "src-tauri", "Package.appxmanifest"),
    join(cwd, "Package.appxmanifest"),
  ];
  // Also scan windows-widget for any .appxmanifest*
  const winDir = join(cwd, "src-tauri", "windows-widget");
  if (existsSync(winDir)) {
    try {
      for (const e of readdirSync(winDir)) {
        if (/\.appxmanifest/i.test(e)) candidates.push(join(winDir, e));
      }
    } catch {
      /* ignore */
    }
  }
  for (const p of candidates) {
    if (!existsSync(p)) continue;
    const raw = readFileSync(p, "utf-8");
    const m = raw.match(/\bPublisher="([^"]+)"/i);
    if (m?.[1]) return { publisher: m[1], path: p };
  }
  return { publisher: "CN=TauriWidgetsDev", path: null };
}

/** RFC4122 v4-ish GUID for COM CLSID placeholders. */
export function cryptoRandomGuid(): string {
  const bytes = new Uint8Array(16);
  for (let i = 0; i < 16; i++) bytes[i] = Math.floor(Math.random() * 256);
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  const hex = [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

/**
 * The resolver binary of the plugin crate: `TAURI_WIDGETS_RESOLVE_STDIN`, else
 * `cargo run --bin resolve-stdin` of the tauri-plugin-widgets version src-tauri depends on.
 */
function runResolveStdin(input: string, cwd: string): string {
  const opts = { input, encoding: "utf8" as const, maxBuffer: 64 << 20 };
  const bin = process.env.TAURI_WIDGETS_RESOLVE_STDIN;
  if (bin) return execFileSync(bin, [], opts);
  const manifest = join(cwd, "src-tauri", "Cargo.toml");
  const meta = JSON.parse(
    execFileSync("cargo", ["metadata", "--format-version", "1", "--manifest-path", manifest], {
      encoding: "utf8",
      maxBuffer: 256 << 20,
    }),
  ) as { packages: { name: string; manifest_path: string }[] };
  const pkg = meta.packages.find((p) => p.name === "tauri-plugin-widgets");
  if (!pkg) throw new Error("tauri-plugin-widgets is not a dependency of src-tauri/Cargo.toml");
  const target = join(cwd, "src-tauri", "target");
  return execFileSync(
    "cargo",
    ["run", "--quiet", "--release", "--manifest-path", pkg.manifest_path, "--bin", "resolve-stdin", "--target-dir", target],
    { ...opts, stdio: ["pipe", "pipe", "inherit"] },
  );
}

/**
 * Widgets Board cards for bundled default configs (ADR 0008 §1): the C# provider draws only
 * Adaptive Cards, so the Rust host's own `board_card` builds them now, normalized for Windows
 * like a host write. Resolved at time 0 (base layouts, no `entries`) with the default locale.
 */
export function boardCards(widgets: Record<string, unknown>, cwd: string): Record<string, unknown> {
  const ids = Object.keys(widgets);
  const input = ids
    .map((id) => JSON.stringify({ config: widgets[id], ctx: { nowMs: 0, locale: "" }, board: true, normalize: true }))
    .join("\n");
  const rows = runResolveStdin(input + "\n", cwd).trim().split("\n");
  const cards: Record<string, unknown> = {};
  ids.forEach((id, i) => {
    const card = JSON.parse(rows[i] ?? "null")?.boardCard;
    if (!card) throw new Error(`widget "${id}": no Widgets Board card (no small / medium / large layout)`);
    cards[id] = card;
  });
  return cards;
}
