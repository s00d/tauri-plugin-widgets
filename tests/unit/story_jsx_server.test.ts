// JSX on servers (ADR 0008 §9): the built `/jsx`, `/jsx-runtime` and `/jsx-dev-runtime`
// load no `@tauri-apps/*` module, so a Node server builds push bodies and shares the app's
// `defineWidget` modules. Reads the built `dist-js` (run `pnpm build` first, as CI does).
import { existsSync, readFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { pathToFileURL } from "node:url";
import { inflateRawSync } from "node:zlib";
import ts from "typescript";
import { describe, expect, it, vi } from "vitest";

// Loading a Tauri module on the server is the failure: its factory throws.
vi.mock("@tauri-apps/api/core", () => {
  throw new Error("@tauri-apps/api/core was loaded");
});
vi.mock("@tauri-apps/api/event", () => {
  throw new Error("@tauri-apps/api/event was loaded");
});

const root = join(__dirname, "../..");
const dist = join(root, "dist-js");
const ENTRIES = ["jsx", "jsx-runtime", "jsx-dev-runtime"].flatMap((n) => [`${n}.js`, `${n}.cjs`]);

type Edges = { load: string[]; lazy: string[] };

/** Module specifiers of one file: `load` = evaluated when the file loads (import / export
 *  from / a top-level `require`), `lazy` = `import()` or a `require` inside a function. */
function edges(file: string): Edges {
  const src = ts.createSourceFile(file, readFileSync(file, "utf8"), ts.ScriptTarget.Latest, true);
  const out: Edges = { load: [], lazy: [] };
  const visit = (node: ts.Node, inFunction: boolean): void => {
    if ((ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) && node.moduleSpecifier && ts.isStringLiteral(node.moduleSpecifier)) {
      out.load.push(node.moduleSpecifier.text);
    } else if (ts.isCallExpression(node) && node.arguments.length === 1 && ts.isStringLiteral(node.arguments[0])) {
      const spec = node.arguments[0].text;
      if (node.expression.kind === ts.SyntaxKind.ImportKeyword) out.lazy.push(spec);
      else if (ts.isIdentifier(node.expression) && node.expression.text === "require") (inFunction ? out.lazy : out.load).push(spec);
    }
    ts.forEachChild(node, (c) => visit(c, inFunction || ts.isFunctionLike(c)));
  };
  visit(src, false);
  return out;
}

/** The load graph from `entry`: every file it evaluates and every lazy edge it leaves. */
function loadGraph(entry: string): { files: string[]; bare: string[]; lazy: string[] } {
  const files: string[] = [];
  const bare = new Set<string>();
  const lazy = new Set<string>();
  const walk = (file: string): void => {
    if (files.includes(file)) return;
    files.push(file);
    const e = edges(file);
    for (const spec of e.load) {
      if (spec.startsWith(".")) walk(join(dirname(file), spec));
      else bare.add(spec);
    }
    for (const spec of e.lazy) lazy.add(spec.startsWith(".") ? basename(spec) : spec);
  };
  walk(join(dist, entry));
  return { files: files.map((f) => basename(f)), bare: [...bare], lazy: [...lazy] };
}

// Stryker's sandbox does not build dist-js; the mutated code (widget-src) is not read here.
describe.skipIf(!!process.env.STRYKER_MUTATOR_WORKER)("JSX on a server", () => {
  /**
   * Given the built JSX entries in ESM and CJS,
   * When their load graphs are walked,
   * Then no file imports `@tauri-apps/*`, and the only lazy edges are the kit's app-side
   * calls (the `instances` / `activity` / `surfaces` API chunks), which a server never calls.
   */
  it.each(ENTRIES)("%s loads nothing from @tauri-apps", (entry) => {
    expect(existsSync(join(dist, entry)), `dist-js/${entry} missing: run pnpm build`).toBe(true);
    const graph = loadGraph(entry);
    expect(graph.bare.filter((s) => s.startsWith("@tauri-apps/")), `load graph: ${graph.files.join(", ")}`).toStrictEqual([]);
    for (const target of graph.lazy) expect(target).toMatch(/^(instances|activity|surfaces)-[\w-]+\.c?js$/);
  });

  /**
   * Given a Node server that imports only the built `/jsx` and `/jsx-runtime` (Tauri modules
   * throw when loaded),
   * When it declares the app's widget with `defineWidget`, builds the delivery layout of
   * `tests/activity-push/fcm-start.json` as JSX and wraps it in the push crate's FCM data shape
   * (the content state decoded from its envelope),
   * Then nothing from Tauri loads, the layout equals the fixture's, and the kit's config is
   * plain JSON.
   */
  it("builds a push body and shares a defineWidget module", async () => {
    const jsxMod = await import(pathToFileURL(join(dist, "jsx.js")).href);
    const { jsx, jsxs } = await import(pathToFileURL(join(dist, "jsx-runtime.js")).href);
    const { VStack, Text, Progress, defineWidget } = jsxMod;

    // What `<VStack …><Text …>…</Text>…</VStack>` compiles to with the automatic runtime.
    const layout = jsxs(VStack, {
      spacing: 6,
      alignment: "leading",
      padding: 12,
      children: [
        jsx(Text, { fontSize: 15, fontWeight: "semibold", lineLimit: 1, children: "Order #42" }),
        jsx(Text, { fontSize: 13, lineLimit: 2, children: "Driver en route" }),
        jsx(Progress, { value: 0.3, tint: "#34C759" }),
      ],
    });
    const fixture = JSON.parse(readFileSync(join(root, "tests/activity-push/fcm-start.json"), "utf8"));
    // The push crate always sends the content state as an envelope (ADR 0015): `{"n", "z"}`.
    const envelope = JSON.parse(fixture.message.data.content);
    const plain = inflateRawSync(Buffer.from(envelope.z, "base64")).toString("utf8");
    expect(Buffer.byteLength(plain)).toBe(envelope.n);
    const expected = JSON.parse(plain);
    expect(layout).toStrictEqual(expected.layout);

    const content = { ...expected, layout };
    const data = { tauriWidgets: "activity", event: "start", content: JSON.stringify(content), group: "group.com.example.app" };
    // Same content, compared as JSON: the crate writes object keys sorted, JSX in prop order.
    expect({ ...data, content: JSON.parse(data.content) }).toStrictEqual({ ...fixture.message.data, content: expected });

    const order = defineWidget({ data: { eta: "", progress: 0 } });
    const config = order.config({ small: jsx(order.jsx.Text, { children: order.ref("data.eta") }) });
    expect(config).toStrictEqual({ data: { eta: "", progress: 0 }, small: { type: "text", content: "{{data.eta}}" } });
  });
});
