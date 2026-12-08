// Model: `toJsx` against the JSON it prints. fast-check builds configs (data / state /
// strings / templates, layouts, entries / fallback, every element kind, `repeat` with loop
// variables and `index`, `use` with args, `bind` / `when` / `set` with local and root paths,
// text with placeholders and characters JSX text cannot hold, elements JSX cannot build in
// their key order); the printed TSX is compiled (TypeScript, react-jsx) and run against the
// real components, and its result must be the same JSON bytes. The constructor's presets go
// through the same round trip, print as JSX only, and type-check (tsc) with a richer config.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import fc from "fast-check";
import ts from "typescript";
import { describe, expect, it, vi } from "vitest";
import * as jsxApi from "tauri-plugin-widgets-api/jsx";
import * as runtime from "tauri-plugin-widgets-api/jsx-runtime";
import { toJsx } from "tauri-plugin-widgets-api/jsx";
import { exportConfig } from "../../docs/app/components/content/constructor/model";

vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => true, addPluginListener: async () => ({ unregister() {} }) }));

/* eslint-disable @typescript-eslint/no-explicit-any */
type Json = any;
const root = join(__dirname, "../..");

const transpileOptions: ts.CompilerOptions = {
  jsx: ts.JsxEmit.ReactJSX,
  jsxImportSource: "tauri-plugin-widgets-api",
  module: ts.ModuleKind.CommonJS,
  target: ts.ScriptTarget.ES2021,
  // What `ts.transpileModule` sets: each file on its own, no lib, no import resolution, no checker.
  isolatedModules: true,
  noLib: true,
  noResolve: true,
  noCheck: true,
  suppressOutputPathCheck: true,
};

/** Compile printed modules the way an app does (react-jsx, this package as the source), as
 *  `ts.transpileModule` would one by one, but in one program: no program (and its setup)
 *  per module. */
function transpileAll(sources: string[]): string[] {
  const files = new Map(sources.map((s, i) => [`m${i}.tsx`, ts.createSourceFile(`m${i}.tsx`, s, ts.ScriptTarget.ES2021)]));
  const out = new Map<string, string>();
  const host = ts.createCompilerHost(transpileOptions);
  host.getSourceFile = (f) => files.get(f);
  host.fileExists = (f) => files.has(f);
  host.writeFile = (f, text) => out.set(f.replace(/\.js$/, ".tsx"), text);
  ts.createProgram([...files.keys()], transpileOptions, host).emit();
  return [...files.keys()].map((f) => out.get(f) ?? (() => { throw new Error(`no output for ${f}`); })());
}

/** Run a compiled module: its default export. */
function run(outputText: string): unknown {
  const modules: Record<string, unknown> = { "tauri-plugin-widgets-api/jsx": jsxApi, "tauri-plugin-widgets-api/jsx-runtime": runtime };
  const exports: Record<string, unknown> = {};
  new Function("require", "exports", outputText)((id: string) => modules[id] ?? (() => { throw new Error(`unexpected import ${id}`); })(), exports);
  return exports.default;
}
const roundTripAll = (configs: Json[]) => transpileAll(configs.map((c) => toJsx(c))).map((js) => JSON.stringify(run(js), null, 2));
const roundTrip = (config: Json) => roundTripAll([config])[0];

// ── Generated configs ──────────────────────────────────────────────────────────────────

/** Strings JSX text / attributes / template literals must escape, and placeholders. */
const piece = fc.constantFrom(
  "a", "Hi", " ", "  x", "y ", "a&b", "<b>", "{x}", "}", "`", "${a}", "\\", '"q"', "'", "\n", "\t", "\u2028", "\ud800", "\udc00", "😀", "é",
  "{{item.title}}", "{{item.a.0}}", "{{index}}", "{{index.x}}", "{{task.done}}", "{{it}}", "{{arg.title}}", "{{arg.n}}",
  "{{data.n}}", "{{t.hello}}", "{{state.on}}", "{{ item.x }}", "{{item..x}}", "{{item.a-b}}", "{{item.01}}", "{{Text.x}}", "{{x}}",
);
const str = fc.array(piece, { maxLength: 4 }).map((p) => p.join(""));
const exactRef = fc.constantFrom("{{item.title}}", "{{index}}", "{{arg.n}}", "{{data.n}}", "{{t.hello}}", "{{task.sub}}", "{{env.isStale}}", "{{nope.x}}");
const path = fc.constantFrom("data.n", "data.items", "state.on", "env.isStale", "item.title", "item.0", "task.done", "index", "arg.p", "it", "t.hello", "x.y-z", "item.");
const num = fc.oneof(fc.integer({ min: -5, max: 100 }), fc.double({ min: -100, max: 100, noNaN: true, noDefaultInfinity: true }));
const json: fc.Arbitrary<Json> = fc.letrec<{ v: Json }>((tie) => ({
  v: fc.oneof(
    { depthSize: "small" },
    str,
    num,
    fc.boolean(),
    fc.constant(null),
    fc.array(tie("v"), { maxLength: 3 }),
    fc.array(fc.tuple(fc.constantFrom("a", "b-c", "__proto__", "0", "default", "x y"), tie("v")), { maxLength: 3 }).map((e) => Object.fromEntries(e)),
  ),
})).v;

const cond: fc.Arbitrary<Json> = fc.letrec<{ c: Json }>((tie) => ({
  c: fc.oneof(
    { depthSize: "small" },
    fc.record({ path }),
    fc.record({ path, eq: fc.oneof(str, fc.integer(), fc.boolean()) }),
    fc.record({ path, gt: fc.integer({ min: -2, max: 2 }) }),
    fc.record({ not: tie("c") }),
    fc.record({ all: fc.array(tie("c"), { maxLength: 2 }) }),
    fc.record({ any: fc.array(tie("c"), { maxLength: 2 }) }),
  ),
})).c;
const bind = fc.array(fc.tuple(fc.constantFrom("value", "content", "isOn", "opacity"), fc.oneof(path, num)), { minLength: 1, maxLength: 2 }).map((e) => Object.fromEntries(e));
const set = fc.array(fc.tuple(fc.constantFrom("on", "n", "tab"), fc.oneof(str, fc.constantFrom("$toggle", "$inc"), num)), { minLength: 1, maxLength: 2 }).map((e) => Object.fromEntries(e));
const args = fc.array(fc.tuple(fc.constantFrom("title", "n", "p", "x y"), fc.oneof(exactRef, str, num, json)), { maxLength: 3 }).map((e) => Object.fromEntries(e));

/** Own props: plain keys, keys JSX cannot take (`key`, `a-b`, `__proto__`), `bind` / `when` / `set`. */
const props = fc.array(
  fc.oneof(
    fc.tuple(fc.constantFrom("spacing", "padding", "fontSize", "opacity"), num),
    fc.tuple(fc.constantFrom("color", "url", "title", "label", "content", "text", "systemName"), str),
    fc.tuple(fc.constantFrom("background", "frame", "items", "chartData"), json),
    fc.tuple(fc.constant("bind"), bind),
    fc.tuple(fc.constant("when"), cond),
    fc.tuple(fc.constant("set"), set),
    fc.tuple(fc.constantFrom("key", "a-b", "__proto__", "$x"), json),
  ),
  { maxLength: 4 },
);

const CONTAINERS = ["vstack", "hstack", "zstack", "grid", "container", "list", "link"];
const TEXT_LIKE: Record<string, string> = { text: "content", label: "text", button: "label" };
const LEAVES = ["image", "progress", "gauge", "toggle", "divider", "spacer", "date", "chart", "shape", "timer", "canvas"];

/** An element from its entries; `mix` puts `type` / `children` / the text field elsewhere
 *  (JSX cannot build that order: it must stay a literal, same bytes). */
const build = (entries: [string, unknown][], mix: number) => {
  const e = [...entries];
  if (mix % 5 === 1 && e.length > 2) e.push(e.splice(1, 1)[0]!);
  if (mix % 7 === 2) e.reverse();
  return Object.fromEntries(e);
};

const element: fc.Arbitrary<Json> = fc.letrec<{ el: Json }>((tie) => ({
  el: fc.oneof(
    { depthSize: "small", withCrossShrink: true },
    fc.tuple(fc.constantFrom(...LEAVES), props, fc.nat()).map(([type, p, mix]) => build([["type", type], ...p], mix)),
    fc.tuple(fc.constantFrom(...Object.keys(TEXT_LIKE)), str, props, fc.nat()).map(([type, text, p, mix]) =>
      build([["type", type], [TEXT_LIKE[type]!, text], ...p.filter(([k]) => k !== TEXT_LIKE[type])], mix),
    ),
    fc.tuple(fc.constantFrom(...CONTAINERS), props, fc.array(tie("el"), { maxLength: 3 }), fc.nat()).map(([type, p, kids, mix]) =>
      build([["type", type], ...p.filter(([k]) => k !== "children"), ...(kids.length || mix % 3 === 0 ? [["children", kids] as [string, unknown]] : [])], mix),
    ),
    fc
      .tuple(path, fc.option(fc.constantFrom("item", "task", "it", "Text", "index", "arg", "a-b", "widget", "ref", "item2", ""), { nil: undefined }), fc.option(fc.nat(5), { nil: undefined }), fc.option(cond, { nil: undefined }), tie("el"), fc.nat())
      .map(([each, as, limit, when, template, mix]) =>
        build(
          [["type", "repeat"], ["each", each], ...(as !== undefined ? [["as", as] as [string, unknown]] : []), ...(limit !== undefined ? [["limit", limit] as [string, unknown]] : []), ...(when !== undefined ? [["when", when] as [string, unknown]] : []), ["template", template]],
          mix,
        ),
      ),
    fc.tuple(fc.constantFrom("row", "label", "nope"), args, props, fc.nat()).map(([template, a, p, mix]) =>
      build([["type", "use"], ["template", template], ...(Object.keys(a).length ? [["args", a] as [string, unknown]] : []), ...p], mix),
    ),
  ),
})).el;

/** A config in the order `config()` builds the top level (elements in any order). */
const config: fc.Arbitrary<Json> = fc
  .record(
    {
      version: fc.constant(1),
      data: fc.dictionary(fc.constantFrom("n", "items", "on"), json, { maxKeys: 3 }),
      state: fc.dictionary(fc.constantFrom("on", "n", "tab"), json, { maxKeys: 2 }),
      strings: fc.constant({ en: { hello: "Hello" }, de: { hello: "Hallo" } }),
      defaultLocale: fc.constant("en"),
      templates: fc.dictionary(fc.constantFrom("row", "label", "card", "x-y"), element, { maxKeys: 2 }),
      small: element,
      medium: element,
      accessory: element,
      entries: fc.array(fc.record({ at: fc.nat(), small: element }, { requiredKeys: ["at"] }), { maxLength: 2 }),
      fallback: fc.record({ small: element }),
      transition: fc.constant("opacity"),
    },
    { requiredKeys: [] },
  )
  .map((c) => JSON.parse(JSON.stringify(c)));

describe("toJsx: the printed TSX builds the same JSON", () => {
  // Fixed seed, one compile for all cases: the same 100 configs every run (a fixed amount of work), one TypeScript program for all.
  it("any config: compiled and run, the TSX gives the config's JSON byte for byte", () => {
    const cases = fc.sample(config, { numRuns: 100, seed: 42 });
    const got = roundTripAll(cases);
    cases.forEach((c, i) => expect(got[i], JSON.stringify(c)).toBe(JSON.stringify(c, null, 2)));
  });
});

// ── Presets ────────────────────────────────────────────────────────────────────────────

const vue = readFileSync(join(root, "docs/app/components/content/WidgetConstructor.vue"), "utf8");
const templateIds = [...(vue.match(/const TEMPLATES = \[([\s\S]*?)\n\]/)?.[1] ?? "").matchAll(/id: '([^']+)'/g)].map((m) => m[1]!);
const fixtureOf = (id: string) => JSON.parse(readFileSync(join(root, "tests/cases", `${id}.json`), "utf8")).fixture as string;
const presets = [...new Set([...templateIds.map(fixtureOf), ...readdirSync(join(root, "tests/fixtures/presets")).map((f) => `presets/${f.replace(/\.json$/, "")}`)])].sort();
const exported = (fixture: string) => exportConfig(JSON.parse(readFileSync(join(root, "tests/fixtures", `${fixture}.json`), "utf8")));

/** A config with everything typed: data / state / strings / templates, repeat, use, set. */
const RICH = {
  version: 1,
  data: { title: "Tasks", progress: 0.4, items: [{ title: "A", done: true, tags: ["x"] }] },
  state: { expanded: false, n: 0 },
  strings: { en: { more: "More" }, de: { more: "Mehr" } },
  defaultLocale: "en",
  templates: {
    row: {
      type: "hstack",
      spacing: 6,
      children: [
        { type: "toggle", isOn: false, bind: { isOn: "arg.done" } },
        { type: "text", content: "{{arg.title}}", when: { path: "arg.title", ne: "" } },
        { type: "progress", value: 0, bind: { value: "arg.p" } },
      ],
    },
  },
  small: {
    type: "vstack",
    spacing: 6,
    children: [
      { type: "text", content: "{{data.title}} ({{t.more}})", fontWeight: "semibold" },
      { type: "progress", value: 0, bind: { value: "data.progress" } },
      {
        type: "repeat",
        each: "data.items",
        as: "task",
        limit: 3,
        template: {
          type: "vstack",
          children: [
            { type: "use", template: "row", args: { title: "{{task.title}}", done: "{{task.done}}", p: "{{data.progress}}" } },
            { type: "repeat", each: "task.tags", template: { type: "text", content: "{{index}}. {{item}} of {{task.title}}" } },
          ],
        },
      },
      { type: "button", label: "More", set: { expanded: "$toggle", n: "$inc" } },
      { type: "text", content: "open", when: { path: "state.expanded", eq: true } },
    ],
  },
};

describe("exportConfig", () => {
  // Given a constructor config with extra-large layouts, a non-layout option and empty children,
  // When it is exported,
  // Then the extra-large roots sit with the layouts (before the options) and are normalized like
  // the others (no empty `children`), the order and shape `toJsx` builds.
  it("treats extraLarge / extraLargePortrait as layouts", () => {
    const c = exportConfig({
      transition: "opacity",
      extraLargePortrait: { type: "vstack", children: [] },
      extraLarge: { type: "vstack", children: [] },
      small: { type: "text", content: "a" },
    } as never);
    expect(Object.keys(c)).toStrictEqual(["version", "extraLargePortrait", "extraLarge", "small", "transition"]);
    expect(c.extraLarge).toStrictEqual({ type: "vstack" });
    expect(c.extraLargePortrait).toStrictEqual({ type: "vstack" });
  });
});

describe("toJsx on the constructor's presets", () => {
  it.each(presets)("%s: the TSX gives the exported JSON byte for byte, every element as JSX", (fixture) => {
    const c = exported(fixture);
    expect(roundTrip(c)).toBe(JSON.stringify(c, null, 2));
    expect(toJsx(c as Json)).not.toMatch(/type: "/);
  });

  it("the rich config round-trips with handles for loop variables, `index` and `arg`", () => {
    const src = toJsx(RICH as Json);
    expect(roundTrip(RICH)).toBe(JSON.stringify(RICH, null, 2));
    expect(src).not.toMatch(/type: "/);
    expect(src).toContain("bind={{ isOn: arg.done }}");
    expect(src).toContain("{(task) => (");
    expect(src).toContain("{(item, index) => <Text>{index}. {item} of {task.title}</Text>}");
    expect(src).toContain('args={{ title: task.title, done: task.done, p: ref("data.progress") }}');
    expect(src).toContain("row: (arg: PathHandle<");
    expect(src).toContain('declare module "tauri-plugin-widgets-api/jsx" {\n  interface Register {\n    widget: typeof widget;\n  }\n}');
  });

  // Each printed module registers its own kit (`interface Register`), so each is checked in
  // its own program (they share the parsed package sources).
  it("the printed TSX of every preset and the rich config type-checks against its registered kit (tsc, strict)", () => {
    const dir = join(root, "tests/unit/to-jsx-types");
    const files = new Map<string, string>([
      ...presets.map((f) => [join(dir, `${f.replace(/\W/g, "_")}.tsx`), toJsx(exported(f) as Json)] as const),
      [join(dir, "rich.tsx"), toJsx(RICH as Json)],
    ]);
    const options: ts.CompilerOptions = {
      target: ts.ScriptTarget.ES2021,
      module: ts.ModuleKind.ESNext,
      moduleResolution: ts.ModuleResolutionKind.Bundler,
      strict: true,
      noEmit: true,
      skipLibCheck: true,
      jsx: ts.JsxEmit.ReactJSX,
      jsxImportSource: "tauri-plugin-widgets-api",
      paths: { "tauri-plugin-widgets-api": [join(root, "guest-js/index.ts")], "tauri-plugin-widgets-api/*": [join(root, "guest-js/*")] },
    };
    const host = ts.createCompilerHost(options);
    const { fileExists, readFile } = host;
    host.fileExists = (f) => files.has(f) || fileExists.call(host, f);
    host.readFile = (f) => files.get(f) ?? readFile.call(host, f);
    const getSourceFile = host.getSourceFile;
    const parsed = new Map<string, ts.SourceFile | undefined>();
    host.getSourceFile = (f, lang, ...rest) => {
      if (files.has(f)) return ts.createSourceFile(f, files.get(f)!, lang);
      if (!parsed.has(f)) parsed.set(f, getSourceFile.call(host, f, lang, ...rest));
      return parsed.get(f);
    };
    let program: ts.Program | undefined;
    const errors = [...files.keys()].flatMap((file) => {
      program = ts.createProgram([file], options, host, program);
      return ts.getPreEmitDiagnostics(program).map((d) => {
        const at = d.file ? `${d.file.fileName.slice(dir.length + 1)}:${d.file.getLineAndCharacterOfPosition(d.start!).line + 1}` : "";
        return `${at} ${ts.flattenDiagnosticMessageText(d.messageText, "\n").split("\n")[0]}`;
      });
    });
    expect(errors).toStrictEqual([]);
  }, 120_000);
});
