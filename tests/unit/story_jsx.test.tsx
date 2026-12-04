// JSX authoring (ADR 0007 C): a JSX tree evaluates to exactly the JSON layout.
// Compiled with the automatic runtime against guest-js/ (see vitest.config.ts).
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import * as components from "tauri-plugin-widgets-api/jsx";
import { Button, HStack, Image, Label, Link, Progress, Shape, Spacer, Text, VStack, ZStack } from "tauri-plugin-widgets-api/jsx";
import * as runtime from "tauri-plugin-widgets-api/jsx-runtime";
import * as devRuntime from "tauri-plugin-widgets-api/jsx-dev-runtime";

const root = join(__dirname, "../..");
const readJson = (p: string) => JSON.parse(readFileSync(join(root, p), "utf8"));

describe("JSX → WidgetElement JSON", () => {
  // Given nested stacks with props, When the JSX evaluates, Then each element is its type plus its props and children in order.
  it("nests layouts; props are the element's fields", () => {
    expect(
      <VStack spacing={8} padding={12}>
        <HStack alignment="center">
          <Image systemName="car.fill" size={15} />
          <Spacer />
        </HStack>
        <Progress value={0.4} tint="#34c759" />
      </VStack>,
    ).toStrictEqual({
      type: "vstack",
      spacing: 8,
      padding: 12,
      children: [
        {
          type: "hstack",
          alignment: "center",
          children: [{ type: "image", systemName: "car.fill", size: 15 }, { type: "spacer" }],
        },
        { type: "progress", value: 0.4, tint: "#34c759" },
      ],
    });
  });

  // Given text, label and button with string / number children, When they evaluate, Then the pieces join into content / text / label.
  it("string and number children become the text field of text-like elements", () => {
    const eta = 12;
    expect(<Text fontSize={13}>Arrives in {eta} min</Text>).toStrictEqual({ type: "text", fontSize: 13, content: "Arrives in 12 min" });
    expect(<Label systemName="bolt">Fast</Label>).toStrictEqual({ type: "label", systemName: "bolt", text: "Fast" });
    expect(<Button action="stop">Stop</Button>).toStrictEqual({ type: "button", action: "stop", label: "Stop" });
    expect(<Text content="{{data.eta}}′" />).toStrictEqual({ type: "text", content: "{{data.eta}}′" });
  });

  // Given fragments, mapped arrays and null / false / undefined holes, When the stack evaluates, Then children are the flat list of elements.
  it("fragments and arrays flatten; null / false / undefined drop out", () => {
    const items = ["a", "b"];
    const late = false;
    const missing = undefined;
    expect(
      <ZStack>
        <>
          <Text>first</Text>
          {items.map((i) => (
            <Text>{i}</Text>
          ))}
        </>
        {late && <Text>Running late</Text>}
        {null}
        {missing}
        {!late ? <Shape shapeType="circle" /> : null}
      </ZStack>,
    ).toStrictEqual({
      type: "zstack",
      children: [
        { type: "text", content: "first" },
        { type: "text", content: "a" },
        { type: "text", content: "b" },
        { type: "shape", shapeType: "circle" },
      ],
    });
  });

  // Given a fragment at the root, When it evaluates, Then the result is the array of its elements.
  it("a top-level fragment is the flat array of its children", () => {
    expect(
      <>
        <Spacer />
        {[<Spacer minLength={4} />]}
      </>,
    ).toStrictEqual([{ type: "spacer" }, { type: "spacer", minLength: 4 }]);
  });

  // Given an empty container and an undefined prop, When they evaluate, Then neither `children` nor the prop appears.
  it("a child-less container has no children key; undefined props are left out", () => {
    expect(<VStack />).toStrictEqual({ type: "vstack" });
    expect(<VStack>{false}</VStack>).toStrictEqual({ type: "vstack" });
    expect(<Link url="app://x" action={undefined} />).toStrictEqual({ type: "link", url: "app://x" });
  });

  // Given `when` / `bind` props, When the tree evaluates, Then they are copied as plain JSON.
  it("`when` and `bind` pass through as data", () => {
    expect(
      <VStack when={{ all: [{ path: "env.isStale", ne: true }, { path: "data.n", gt: 0 }] }}>
        <Progress value={0} bind={{ value: "data.progress" }} />
        <Text content="Running late" when={{ path: "data.late" }} />
      </VStack>,
    ).toStrictEqual({
      type: "vstack",
      when: { all: [{ path: "env.isStale", ne: true }, { path: "data.n", gt: 0 }] },
      children: [
        { type: "progress", value: 0, bind: { value: "data.progress" } },
        { type: "text", content: "Running late", when: { path: "data.late" } },
      ],
    });
  });

  // Given text in a container, an element in a text, field plus children, a leaf with children and a tag name, When each evaluates, Then it throws the matching error.
  it("rejects children an element cannot hold", () => {
    // @ts-expect-error text in a container
    expect(() => <VStack>loose text</VStack>).toThrow(/wrap text in <Text>/);
    // @ts-expect-error element in a text
    expect(() => <Text>{<Spacer />}</Text>).toThrow(/text children/);
    // @ts-expect-error both the field and children
    expect(() => <Text content="a">b</Text>).toThrow(/not both/);
    // @ts-expect-error a leaf takes no children
    expect(() => <Image systemName="x"><Spacer /></Image>).toThrow(/no children/);
    expect(() => runtime.jsx("div" as never, {})).toThrow(/not a component/);
  });

  // Given the schema's element types, When the /jsx exports are listed, Then each type has exactly one component and it builds `{type}`.
  it("every schema element type has a component", () => {
    const schema = readJson("schemas/widget-config.v1.json");
    const schemaTypes: string[] = schema.definitions.WidgetElement.oneOf.flatMap((o: { properties: { type: { enum: string[] } } }) => o.properties.type.enum);
    const exported = Object.values(components)
      .filter((c): c is { elementType: string } & (() => unknown) => typeof c === "function" && "elementType" in c)
      .map((c) => c.elementType);
    expect([...exported].sort()).toStrictEqual([...schemaTypes].sort());
    for (const c of Object.values(components)) {
      if (typeof c === "function" && "elementType" in c) expect(c({} as never)).toStrictEqual({ type: c.elementType });
    }
  });

  // Given jsx-dev-runtime, When its exports are compared, Then they are the production runtime's.
  it("the dev runtime is the same runtime", () => {
    expect(devRuntime.jsxDEV).toBe(runtime.jsxDEV);
    expect(devRuntime.Fragment).toBe(runtime.Fragment);
    expect(runtime.jsxs).toBe(runtime.jsx);
  });
});

describe("full layouts equal their JSON", () => {
  // Given the music preset written as JSX, When it evaluates, Then it equals the preset JSON (corpus case).
  it("the music preset (tests/fixtures/presets/music.json)", () => {
    const btn = { backgroundColor: "#1a2744", color: "#e2e8f0", fontSize: 14, textAlignment: "center" } as const;
    const layout = (
      <HStack padding={14} spacing={14} cornerRadius={16} background="#16213e">
        <Shape shapeType="circle" fill="#e94560" size={56} />
        <VStack spacing={6} alignment="leading">
          <Text fontSize={17} fontWeight="semibold" color="#fff" lineLimit={1}>
            Bohemian Rhapsody
          </Text>
          <Text fontSize={12} color="#94a3b8">
            Queen • A Night at the Opera
          </Text>
          <Progress value={0.625} tint="#e94560" label="3:42 / 5:55" color="#94a3b8" />
          <HStack spacing={20}>
            <Button action="music_prev" {...btn}>⏮</Button>
            <Button action="music_toggle" {...btn} backgroundColor="#e94560" color="#ffffff">⏸</Button>
            <Button action="music_next" {...btn}>⏭</Button>
          </HStack>
        </VStack>
      </HStack>
    );
    expect(layout).toStrictEqual(readJson("tests/fixtures/presets/music.json").medium);
  });

  // Given the documented activity template in JSX, When it evaluates, Then it equals the documented JSON (corpus case).
  it("a live activity template (docs/content/2.features/04.live-activities.md)", () => {
    const template = {
      title: "Order {{data.order}}",
      lockScreen: (
        <VStack>
          <Text>{"{{data.driver}} arrives in {{data.eta}} min"}</Text>
          <Progress value={0} bind={{ value: "data.progress" }} />
          <Text when={{ path: "data.late" }}>Running late</Text>
        </VStack>
      ),
      compactTrailing: <Text transition="numeric">{"{{data.eta}}′"}</Text>,
    };
    expect(template).toStrictEqual({
      title: "Order {{data.order}}",
      lockScreen: {
        type: "vstack",
        children: [
          { type: "text", content: "{{data.driver}} arrives in {{data.eta}} min" },
          { type: "progress", value: 0, bind: { value: "data.progress" } },
          { type: "text", content: "Running late", when: { path: "data.late" } },
        ],
      },
      compactTrailing: { type: "text", content: "{{data.eta}}′", transition: "numeric" },
    });
  });
});

describe("JSX types", () => {
  // Given the props type fixture, When tsc checks it, Then valid props compile and every @ts-expect-error hits.
  it("tsc accepts valid props and rejects wrong ones (tests/unit/jsx-types/props.tsx)", () => {
    // Every `@ts-expect-error` in the fixture must hit an error, else tsc fails the run.
    execFileSync(join(root, "node_modules/.bin/tsc"), ["-p", join(__dirname, "jsx-types")], { cwd: root, stdio: "pipe" });
  }, 120_000);
});
