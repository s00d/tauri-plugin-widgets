// Type fixture for story_jsx.test.tsx: `tsc -p tests/unit/jsx-types` must pass. Each
// `@ts-expect-error` line must fail to type-check, or tsc reports the directive as unused.
import type { WidgetElement } from "tauri-plugin-widgets-api/jsx";
import { Button, Image, Progress, Repeat, Text, Use, VStack, path, ref, t } from "tauri-plugin-widgets-api/jsx";

export const ok: WidgetElement = (
  <VStack spacing={8} alignment="leading" when={{ path: "data.n", gt: 0 }}>
    <Text fontWeight="bold">Hi {1}</Text>
    <Text content="{{data.eta}}" />
    <Progress value={0} bind={{ value: "data.progress" }} />
    {false && <Image systemName="star" />}
    <Button action="stop">Stop</Button>
  </VStack>
);

// @ts-expect-error unknown prop
export const unknownProp = <VStack spacng={8} />;

// @ts-expect-error wrong prop type
export const wrongType = <VStack spacing="8" />;

// @ts-expect-error not an alignment of a vstack
export const wrongEnum = <VStack alignment="top" />;

// @ts-expect-error required field missing
export const missingRequired = <Progress />;

// @ts-expect-error text needs `content` or children
export const noText = <Text />;

// @ts-expect-error `content` and children together
export const both = <Text content="a">b</Text>;

// @ts-expect-error an image takes no children
export const leafChildren = <Image systemName="star"><Text>x</Text></Image>;

// @ts-expect-error no intrinsic (lowercase) elements
export const intrinsic = <div />;

// ── No kit registered: paths are strings, `Repeat` / `Use` take the plain JSON fields ──
export const anyPath: string = path("data.anything.at.all");
export const anyRef: string = ref("data.whatever");
export const anyKey: string = t("anyKey");
export const plainBind = <Progress value={0} bind={{ value: "data.eta", label: "x.y" }} />;
export const plainRepeat = <Repeat each="data.items" template={<Text>{"{{item}}"}</Text>} />;
export const plainUse = <Use template="anything" args={{ n: 1 }} />;
export const plainSet = <Button set={{ any: "$inc" }}>+</Button>;

// @ts-expect-error unregistered `Repeat` takes `template`, not a render function
export const renderUnregistered = <Repeat each="data.items">{() => <Text>x</Text>}</Repeat>;
