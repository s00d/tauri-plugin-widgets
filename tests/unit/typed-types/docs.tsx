// The examples of docs/content/3.api/1.jsx.md, as written there: they must type-check.
import { setWidgetConfig } from "tauri-plugin-widgets-api";
import { defineActivity, defineWidget, type PathHandle } from "tauri-plugin-widgets-api/jsx";
import { Progress as PlainProgress, Text as PlainText, VStack as PlainVStack } from "tauri-plugin-widgets-api/jsx";

export async function widgetExample() {
  type Item = { title: string; done: boolean };

  const order = defineWidget({
    data: { eta: "12 min", progress: 0, late: false, items: [] as Item[] },
    state: { expanded: false },
    strings: { en: { arriving: "Arriving" }, de: { arriving: "Unterwegs" } },
    templates: {
      row: (arg: PathHandle<Item>, { HStack, Text, Toggle }) => (
        <HStack spacing={6}>
          <Toggle isOn={false} bind={{ isOn: arg.done }} />
          <Text>{arg.title}</Text>
        </HStack>
      ),
    },
  });

  const { VStack, Text, Progress, Button, Repeat, Use, Toggle } = order.jsx;

  await setWidgetConfig(
    order.config({
      small: (
        <VStack spacing={6}>
          <Text fontWeight="semibold">{order.t("arriving")}</Text>
          <Text>{`ETA ${order.ref("data.eta")}`}</Text>
          <Progress value={0} bind={{ value: "data.progress" }} />
          <Text when={{ path: "data.late", eq: true }} color="#ff9f0a">Running late</Text>
          <Repeat each="data.items" limit={3}>
            {(item) => <Use template="row" args={{ title: item.title, done: item.done }} />}
          </Repeat>
          <Button set={{ expanded: "$toggle" }}>More</Button>
        </VStack>
      ),
    }),
    undefined,
    "order",
  );
  await order.setData("order", { progress: 0.8, eta: "3 min" });

  const handles = (
    <Repeat each="data.items" as="task">
      {(task, index) => (
        <Toggle isOn={false} label={`${index}. ${task.title}`} bind={{ isOn: task.done }} when={{ path: task.title, ne: "" }} />
      )}
    </Repeat>
  );

  type Feed = { posts: { id: string; likes: number }[]; user?: { name: string } };
  const feed = defineWidget<{ data: Feed; state: { selected?: string } }>()({
    data: { posts: [] },
  });
  return [handles, feed, order.path("data.items")];
}

export async function activityExample() {
  const delivery = defineActivity({
    name: "delivery",
    data: { order: "", driver: "", eta: 0, progress: 0, late: false },
    strings: { en: { late: "Running late" } },
  });
  const { VStack, HStack, Image, Text, Progress, Spacer } = delivery.jsx;
  const eta = delivery.ref("data.eta");

  await delivery.register({
    title: `Order ${delivery.ref("data.order")}`,
    lockScreen: (
      <VStack spacing={6} padding={14}>
        <HStack>
          <Image systemName="bicycle" size={18} color="#34c759" />
          <Text fontWeight="semibold">{`${delivery.ref("data.driver")} arrives in ${eta} min`}</Text>
          <Spacer />
        </HStack>
        <Progress value={0} tint="#34c759" bind={{ value: "data.progress" }} />
        <Text fontSize={12} color="#ff9f0a" when={{ any: [{ path: "data.late", eq: true }, { path: "env.isStale", eq: true }] }}>
          {delivery.t("late")}
        </Text>
      </VStack>
    ),
    compactLeading: <Image systemName="bicycle" color="#34c759" />,
    compactTrailing: <Text transition="numeric">{`${eta}′`}</Text>,
    minimal: <Text>{eta}</Text>,
    small: <Text>{`${eta} min`}</Text>,
  });

  await delivery.start("order.42", { order: "#42", driver: "Ann", eta: 12, progress: 0.2, late: false });
  await delivery.update("order.42", { order: "#42", driver: "Ann", eta: 4, progress: 0.8, late: false });
  await delivery.end("order.42", { dismissalPolicy: "immediate" });
}

export const untyped = (
  <PlainVStack spacing={8}>
    <PlainText>{"{{data.driver}} arrives in {{data.eta}} min"}</PlainText>
    <PlainProgress value={0} bind={{ value: "data.progress" }} />
  </PlainVStack>
);
