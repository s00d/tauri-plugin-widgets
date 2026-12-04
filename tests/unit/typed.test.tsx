// Typed layouts (ADR 0009): defineWidget / defineActivity output equals the hand-written
// JSON byte for byte; handles compile to paths / placeholders; the app-side wrappers send
// what the plain API sends; the type rules hold (tsc), their errors stay readable
// (snapshot), declarations have no `any` leak, and a big dashboard stays in a fixed
// type-instantiation budget.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ts from "typescript";
import { defineActivity, defineWidget, type PathHandle } from "tauri-plugin-widgets-api/jsx";
import * as plainJsx from "tauri-plugin-widgets-api/jsx";
import { declarations, directives, hiddenErrors } from "./typed-types/compile";

const calls: { cmd: string; args: unknown }[] = [];
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (cmd: string, args: unknown) => {
    calls.push({ cmd, args });
    return cmd.endsWith("start_activity") ? { id: "x", surface: "desktop" } : true;
  },
  addPluginListener: async () => ({ unregister() {} }),
}));
beforeEach(() => {
  calls.length = 0;
});

const root = join(__dirname, "../..");
const text = (p: string) => readFileSync(join(root, p), "utf8");
const SCHEMA = "https://s00d.github.io/tauri-plugin-widgets/schemas/widget-config.v1.json";
/** A preset file as the typed kit writes it. */
const presetFile = (config: object) => `${JSON.stringify({ $schema: SCHEMA, ...config }, null, 2)}\n`;

describe("typed layouts equal the hand-written JSON byte for byte", () => {
  it("tests/fixtures/presets/fitness.json", () => {
    const kit = defineWidget({});
    const { VStack, HStack, Text, Gauge, Progress, Divider } = kit.jsx;
    const steps = (
      <Gauge value={0.72} min={0} max={1} currentValueLabel="72%" label="Steps" gaugeStyle="circular" tint="#ff6b6b" />
    );
    const bar = (value: number, tint: `#${string}`, label: string) => (
      <Progress value={value} tint={tint} label={label} color="#94a3b8" />
    );
    const config = kit.config(
      {
        small: (
          <VStack padding={12} spacing={8} cornerRadius={16} background="#0d1117">
            <Text fontSize={15} fontWeight="semibold" color="#fff">Activity</Text>
            {steps}
            <HStack spacing={8}>
              {bar(0.45, "#4ecdc4", "Cal")}
              {bar(0.88, "#ffe66d", "H2O")}
            </HStack>
          </VStack>
        ),
        medium: (
          <HStack padding={14} spacing={16} cornerRadius={16} background="#0d1117">
            <VStack spacing={6} alignment="center">
              {steps}
              <Text fontSize={11} color="#94a3b8">7,200 / 10k</Text>
            </VStack>
            <Divider color="#334155" />
            <VStack spacing={6}>
              {bar(0.45, "#4ecdc4", "Calories")}
              {bar(0.88, "#ffe66d", "Water")}
              {bar(0.33, "#ff6b6b", "Exercise")}
            </VStack>
          </HStack>
        ),
      },
      { version: 1 },
    );
    expect(presetFile(config)).toBe(text("tests/fixtures/presets/fitness.json"));
  });

  it("tests/fixtures/presets/probe-agent.json", () => {
    const { VStack, Text, Progress } = defineWidget({}).jsx;
    const config = defineWidget({}).config(
      {
        small: (
          <VStack padding={12} spacing={10} cornerRadius={16} background="#0f172a" alignment="center">
            <Text fontSize={12} fontWeight="semibold" color="#38bdf8">AGENT</Text>
            <Text fontSize={40} fontWeight="bold" color="#f8fafc">OK</Text>
            <Progress value={0.42} total={1} label="probe" tint="#f59e0b" />
          </VStack>
        ),
      },
      { version: 1 },
    );
    expect(presetFile(config)).toBe(text("tests/fixtures/presets/probe-agent.json"));
  });

  it("tests/fixtures/presets/upcoming-payments-empty.json", () => {
    const kit = defineWidget({});
    const { VStack, ZStack, Text, Label, Shape, Image, Spacer } = kit.jsx;
    const bg = { light: "#F2F2F7", dark: "#1C1C1E" } as const;
    const check = (circle: number, icon: number) => (
      <ZStack alignment="center">
        <Shape shapeType="circle" fill="#263878FA" size={circle} />
        <Image systemName="checkmark.circle.fill" size={icon} color="#3878FA" />
      </ZStack>
    );
    const empty = (fontSize: number, rounded: boolean) => (
      <Text fontSize={fontSize} fontWeight="semibold" fontDesign={rounded ? "rounded" : undefined} color="secondaryLabel" alignment="center" lineLimit={2}>
        No upcoming payments
      </Text>
    );
    const title = (
      <Label systemName="calendar.badge.clock" fontSize={11} fontWeight="bold" color="label" iconColor="#3878FA" spacing={4}>
        Upcoming
      </Label>
    );
    const config = kit.config(
      {
        small: (
          <VStack padding={14} spacing={10} cornerRadius={16} background={bg}>
            <Spacer />
            {check(48, 28)}
            {empty(13, true)}
            <Spacer />
          </VStack>
        ),
        medium: (
          <VStack padding={12} spacing={8} cornerRadius={16} background={bg}>
            {title}
            <Spacer />
            {check(40, 22)}
            {empty(12, false)}
            <Spacer />
          </VStack>
        ),
        large: (
          <VStack padding={14} spacing={10} cornerRadius={16} background={bg}>
            {title}
            <Spacer />
            {check(52, 30)}
            {empty(14, true)}
            <Spacer />
          </VStack>
        ),
      },
      { version: 1 },
    );
    expect(presetFile(config)).toBe(text("tests/fixtures/presets/upcoming-payments-empty.json"));
  });

  it("the config of tests/fixtures/resolve/state.json (state, set, bind, when, repeat, link)", () => {
    type Tab = { id: string; label: string };
    const kit = defineWidget<{ state: { tab: string; done: boolean; count: number; items: Tab[]; seen?: boolean } }>()({
      state: { tab: "a", done: false, count: 0, items: [{ id: "a", label: "A" }, { id: "b", label: "B" }] },
    });
    const { VStack, Text, Toggle, Button, Repeat, Link } = kit.jsx;
    const config = kit.config({
      small: (
        <VStack>
          <Text>{`tab=${kit.ref("state.tab")} count=${kit.ref("state.count")} [{{state.missing}}]`}</Text>
          <Toggle isOn={false} label="Done" bind={{ isOn: "state.done" }} set={{ done: "$toggle" }} />
          <Button set={{ count: "$inc" }} action="counted">+1</Button>
          <Repeat each="state.items" as="it">
            {(it) => <Button set={{ tab: it.id, seen: true }}>{it.label}</Button>}
          </Repeat>
          <Text when={{ path: "state.tab", eq: "b" }}>only on tab b</Text>
          <Text when={{ not: { path: "state.done" } }}>not done</Text>
          <Link set={{ tab: null }}>
            <Text>reset</Text>
          </Link>
        </VStack>
      ),
    });
    const fixture = JSON.parse(text("tests/fixtures/resolve/state.json")).config;
    expect(JSON.stringify(config)).toBe(JSON.stringify(fixture));
  });

  it("the config of tests/fixtures/resolve/templates.json (use, args, templates in templates)", () => {
    const kit = defineWidget({
      data: { cpu: 0.5, items: [{ n: "a" }, { n: "b" }] },
      strings: { en: { cpu: "CPU" } },
      templates: {
        label: (arg: PathHandle<{ text: string }>, { Text }) => <Text content={`[${arg.text}]`} fontSize={10} />,
        row: (arg: PathHandle<{ title: string; p: number }>, { HStack, Use, Progress }) => (
          <HStack spacing={2}>
            <Use template="label" args={{ text: arg.title }} />
            <Progress value={0} bind={{ value: arg.p }} />
          </HStack>
        ),
      },
    });
    const { VStack, Use, Repeat } = kit.jsx;
    const config = kit.config({
      small: (
        <VStack>
          <Use template="row" args={{ title: kit.t("cpu"), p: kit.ref("data.cpu") }} spacing={9} />
          <Repeat each="data.items" as="it">
            {(it, index) => <Use template="label" args={{ text: `${it.n}${index}` }} />}
          </Repeat>
        </VStack>
      ),
    });
    // The fixture also holds an unknown template and a cycle (dropped by the resolver);
    // the typed kit refuses both, so they are left out here.
    const fixture = JSON.parse(text("tests/fixtures/resolve/templates.json")).config;
    const { loopA: _a, loopB: _b, ...templates } = fixture.templates;
    const children = fixture.small.children.filter((c: { template?: string }) => c.template !== "nope" && c.template !== "loopA");
    expect(JSON.stringify(config)).toBe(JSON.stringify({ ...fixture, templates, small: { ...fixture.small, children } }));
  });
});

describe("handles", () => {
  const kit = defineWidget({ data: { rows: [] as { title: string; tags: string[] }[] } });
  const { Repeat, Text, VStack } = kit.jsx;

  // Given nested <Repeat> with handles, When the tree evaluates, Then inner text reads `{{row.title}}`, `{{tag}}` and `{{index}}`.
  it("a nested loop reads its own and the outer item", () => {
    expect(
      <Repeat each="data.rows" as="row">
        {(row) => (
          <VStack>
            <Repeat each={row.tags} as="tag">
              {(tag, i) => <Text bind={{ accessibilityLabel: row.title }}>{`${row.title}/${tag}#${i}`}</Text>}
            </Repeat>
          </VStack>
        )}
      </Repeat>,
    ).toStrictEqual({
      type: "repeat",
      each: "data.rows",
      as: "row",
      template: {
        type: "vstack",
        children: [
          {
            type: "repeat",
            each: "row.tags",
            as: "tag",
            template: { type: "text", content: "{{row.title}}/{{tag}}#{{index}}", bind: { accessibilityLabel: "row.title" } },
          },
        ],
      },
    });
  });

  // Given a shadowed item, an outer index, a leaked handle and a render returning two elements, When each evaluates, Then it throws that kind of error.
  it("refuses an outer item hidden by an inner loop of the same name, an outer index, and a leaked handle", () => {
    expect(() => (
      <Repeat each="data.rows">{(row) => <Repeat each={row.tags}>{() => <Text>{row.title}</Text>}</Repeat>}</Repeat>
    )).toThrow(/`item` of an outer scope is hidden by an inner <Repeat as="item">/);
    expect(() => (
      <Repeat each="data.rows" as="r">{(r, i) => <Repeat each={r.tags} as="t2">{() => <Text>{i}</Text>}</Repeat>}</Repeat>
    )).toThrow(/`index` of an outer scope is hidden/);
    let leaked: unknown;
    <Repeat each="data.rows">{(row) => ((leaked = row.title), <Text>x</Text>)}</Repeat>;
    expect(() => <Text>{leaked as string}</Text>).toThrow(/used outside the <Repeat>/);
    expect(() => <Repeat each="data.rows">{() => [<Text>a</Text>, <Text>b</Text>] as never}</Repeat>).toThrow(/must return one element/);
  });
});

// Registering a kit is type-only: the plain `/jsx` components build the same JSON as the kit's.
describe("plain imports build what the kit builds", () => {
  // Given a kit and the plain imports, When the same tree is written with each, Then the JSON strings are equal.
  it("Repeat with a render function, Use, ref, t, path", () => {
    const kit = defineWidget({
      data: { eta: "", rows: [] as { title: string }[] },
      strings: { en: { hi: "Hi" } },
      templates: { row: (arg: PathHandle<{ title: string }>, { Text }) => <Text>{arg.title}</Text> },
    });
    const tree = (ui: typeof kit.jsx) => (
      <ui.VStack when={{ path: ui.path("data.eta"), exists: true }}>
        <ui.Text>{`${ui.t("hi")} ${ui.ref("data.eta")}`}</ui.Text>
        <ui.Repeat each="data.rows" as="r" limit={3}>
          {(r, i) => <ui.Use template="row" args={{ title: `${r.title}#${i}` }} />}
        </ui.Repeat>
      </ui.VStack>
    );
    const plain = { ...plainJsx } as unknown as typeof kit.jsx;
    expect(JSON.stringify(tree(plain))).toBe(JSON.stringify(tree(kit.jsx)));
    expect(JSON.stringify(tree(plain))).toBe(
      JSON.stringify({
        type: "vstack",
        when: { path: "data.eta", exists: true },
        children: [
          { type: "text", content: "{{t.hi}} {{data.eta}}" },
          { type: "repeat", each: "data.rows", as: "r", limit: 3, template: { type: "use", template: "row", args: { title: "{{r.title}}#{{index}}" } } },
        ],
      }),
    );
  });

  // Given the plain Repeat with a `template` prop, When it evaluates, Then it is the plain element JSON.
  it("Repeat with a template prop stays the plain element", () => {
    const { Repeat, Text } = plainJsx;
    expect(JSON.stringify(<Repeat each="data.rows" template={<Text>{"{{item}}"}</Text>} />)).toBe(
      JSON.stringify({ type: "repeat", each: "data.rows", template: { type: "text", content: "{{item}}" } }),
    );
  });
});

describe("app-side wrappers send what the plain API sends", () => {
  // Given a widget kit, When setData, setState and getState are called, Then the IPC gets the plain API's commands and camelCase args.
  it("setData / setState / getState", async () => {
    const kit = defineWidget({ data: { a: 1 }, state: { on: false } });
    await kit.setData("w", { a: 2 }, { group: "g" });
    await kit.setState("w", { on: "$toggle" });
    await kit.getState("w", { instance: "i" });
    expect(calls).toStrictEqual([
      { cmd: "plugin:widgets|set_widget_data", args: { widgetId: "w", data: { a: 2 }, instance: null, group: "g", skipReload: false } },
      { cmd: "plugin:widgets|set_widget_state", args: { widgetId: "w", patch: { on: "$toggle" }, instance: null, group: null, skipReload: false } },
      { cmd: "plugin:widgets|get_widget_state", args: { widgetId: "w", instance: "i", group: null } },
    ]);
  });

  // Given an activity kit, When it registers, starts, updates and ends, Then each IPC call carries the template once and then only data.
  it("an activity registers its template and sends only data", async () => {
    const ride = defineActivity({ name: "ride", data: { eta: 0, progress: 0 }, strings: { en: { late: "Late" } } });
    const { VStack, Text, Progress } = ride.jsx;
    await ride.register({
      title: "Ride",
      lockScreen: (
        <VStack>
          <Text>{`${ride.ref("data.eta")} min`}</Text>
          <Progress value={0} bind={{ value: "data.progress" }} />
          <Text when={{ path: "env.isStale", eq: true }}>{ride.t("late")}</Text>
        </VStack>
      ),
      small: <Text>{ride.ref("data.eta")}</Text>,
    });
    await ride.start("r1", { eta: 4, progress: 0.1 }, { staleAt: 9 });
    await ride.update("r1", { eta: 3, progress: 0.5 });
    await ride.end("r1", { data: { eta: 0, progress: 1 }, dismissalPolicy: "immediate" });
    expect(calls).toStrictEqual([
      {
        cmd: "plugin:widgets|register_activity_template",
        args: {
          name: "ride",
          group: null,
          layout: {
            title: "Ride",
            lockScreen: {
              type: "vstack",
              children: [
                { type: "text", content: "{{data.eta}} min" },
                { type: "progress", value: 0, bind: { value: "data.progress" } },
                { type: "text", content: "{{t.late}}", when: { path: "env.isStale", eq: true } },
              ],
            },
            small: { type: "text", content: "{{data.eta}}" },
            strings: { en: { late: "Late" } },
          },
        },
      },
      { cmd: "plugin:widgets|start_activity", args: { content: { staleAt: 9, id: "r1", template: "ride", data: { eta: 4, progress: 0.1 } }, group: null } },
      { cmd: "plugin:widgets|update_activity", args: { content: { id: "r1", template: "ride", data: { eta: 3, progress: 0.5 } }, group: null } },
      {
        cmd: "plugin:widgets|end_activity",
        args: { id: "r1", dismissAfterMs: null, content: { id: "r1", template: "ride", data: { eta: 0, progress: 1 } }, dismissalPolicy: "immediate", group: null },
      },
    ]);
  });
});

// Given an activity template whose `small` slot reads `env` (contract v4), when the kit
// builds it, then the JSON is the shared fixture `jsx-env-small.json`, which every port's
// resolver runs (corpus_resolve.test.ts, src/resolve.rs, Swift, Kotlin) and Rust `resolve_activity`
// fills (tests/it/story_activity_small.rs).
describe("`small` and `env` round-trip to the resolver's JSON", () => {
  it("tests/fixtures/resolve/jsx-env-small.json", () => {
    const ride = defineActivity({ name: "ride", data: { eta: 0 }, strings: { en: { late: "Late" } } });
    const { VStack, Text, Toggle, Progress } = ride.jsx;
    const tpl = ride.template({
      small: (
        <VStack>
          <Text>{`${ride.ref("env.platform")}/${ride.ref("env.family")} ${ride.ref("data.eta")}`}</Text>
          <Text when={{ path: "env.isStale", eq: true }}>{ride.t("late")}</Text>
          <Text when={{ not: { path: "env.isFullscreen" } }}>not standby</Text>
          <Text when={{ path: "env.family", in: ["small"] }}>watch</Text>
          <Text when={{ path: "env.platform", eq: "android" }}>android</Text>
          <Toggle isOn={false} bind={{ isOn: "env.isStale" }} />
          <Progress value={0.5} label="x" bind={{ label: "env.family" }} />
        </VStack>
      ),
    });
    const fixture = JSON.parse(text("tests/fixtures/resolve/jsx-env-small.json"));
    expect(tpl).toStrictEqual(fixture.config);
  });
});

describe("types", () => {
  // typed-types: the kits' components; typed-register: the plain `/jsx` imports with a kit
  // registered (`interface Register`), in its own project so the augmentation stays there.
  for (const dir of ["typed-types", "typed-register"]) {
    const project = join(__dirname, dir);

    it(`tsc accepts every positive rule and rejects every negative (${dir}/rules.tsx)`, () => {
      execFileSync(join(root, "node_modules/.bin/tsc"), ["-p", project], { cwd: root, stdio: "pipe" });
    }, 120_000);

    it(`each @ts-expect-error of ${dir} hides exactly the error it names; first lines snapshot`, async () => {
      const source = readFileSync(join(project, "rules.tsx"), "utf8");
      const errors = hiddenErrors(project, "rules.tsx");
      const lines = directives(source).map(({ line, note }) => {
        const hit = errors.filter((e) => e.line === line + 1);
        expect(hit.length, `line ${line + 1} (${note})`).toBeGreaterThan(0);
        return `${line + 1} ${note}\n  ${hit[0].text}`;
      });
      expect(errors.every((e) => directives(source).some((d) => d.line + 1 === e.line))).toBe(true);
      await expect(`${lines.join("\n")}\n`).toMatchFileSnapshot(`./${dir}/errors.txt`);
    }, 120_000);
  }

  it("declarations of /jsx have no `any` but the untyped default context", () => {
    const out = declarations(join(root, "guest-js/jsx.ts"), {
      target: ts.ScriptTarget.ES2021,
      module: ts.ModuleKind.ESNext,
      moduleResolution: ts.ModuleResolutionKind.Bundler,
      strict: true,
      outDir: join(root, "node_modules/.cache/typed-dts"),
    });
    const leaks = [...out]
      .filter(([name]) => name.includes("/jsx"))
      .flatMap(([name, dts]) =>
        dts
          .split("\n")
          .filter((l) => /(?<![\w.])any(?!\??:)\b/.test(l.replace(/\/\*\*.*|^\s*\*.*/, "")))
          // the untyped default context, the `any` test, and "no kit registered"
          .filter((l) => !/C extends Context = any>/.test(l) && !/0 extends 1 & T/.test(l) && !/KitContext<K> : any;/.test(l))
          .map((l) => `${name.split("typed-dts/")[1]}: ${l.trim()}`),
      );
    expect(out.size).toBeGreaterThan(20);
    expect(leaks).toStrictEqual([]);
  }, 120_000);

  it("a large dashboard type-checks within the instantiation budget", () => {
    const out = execFileSync(join(root, "node_modules/.bin/tsc"), ["-p", join(__dirname, "typed-perf"), "--extendedDiagnostics"], {
      cwd: root,
      encoding: "utf8",
    });
    const count = Number(/Instantiations:\s+(\d+)/.exec(out)?.[1]);
    expect(count).toBeGreaterThan(0);
    // Raise only with a reason in the commit message: the budget keeps path types cheap.
    expect(count).toBeLessThan(PERF_BUDGET);
  }, 120_000);
});

// Measured 299,483 (tsc 5.9) when set; the budget leaves room for ~50% growth.
const PERF_BUDGET = 450_000;
