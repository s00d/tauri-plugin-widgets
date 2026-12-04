// The "Direct imports: register the kit" example of docs/content/3.api/1.jsx.md (layout.tsx),
// as written there, against the registered kit of kit.tsx.
import { Progress, Repeat, Text, VStack, ref } from "tauri-plugin-widgets-api/jsx";

export const layout = (
  <VStack>
    <Text>{`ETA ${ref("data.eta")}`}</Text>
    {/* "data.eta" here would be a type error: a string into a number field */}
    <Progress value={0} bind={{ value: "data.progress" }} />
    <Repeat each="data.items">{(item) => <Text>{item.title}</Text>}</Repeat>
  </VStack>
);

// @ts-expect-error the docs' claim: a string path into a number field
export const claim = <Progress value={0} bind={{ value: "data.eta" }} />;
