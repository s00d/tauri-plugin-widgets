// The "Live activities" example of docs/content/3.api/1.jsx.md, as written there (the page
// registers `order`, so the fence is skipped by docs:lint and checked here): one activity kit
// registered for the plain `/jsx` imports. rules.tsx checks the activity rules against it.
import { HStack, Image, Progress, Spacer, Text, VStack, defineActivity, ref, t } from "tauri-plugin-widgets-api/jsx";

export const delivery = defineActivity({
  name: "delivery",
  data: { order: "", driver: "", eta: 0, progress: 0, late: false },
  strings: { en: { late: "Running late" } },
});

declare module "tauri-plugin-widgets-api/jsx" {
  interface Register {
    widget: typeof delivery;
  }
}

export async function activityExample() {
  const eta = ref("data.eta");

  await delivery.register({
    title: `Order ${ref("data.order")}`,
    lockScreen: (
      <VStack spacing={6} padding={14}>
        <HStack>
          <Image systemName="bicycle" size={18} color="#34c759" />
          <Text fontWeight="semibold">{`${ref("data.driver")} arrives in ${eta} min`}</Text>
          <Spacer />
        </HStack>
        <Progress value={0} tint="#34c759" bind={{ value: "data.progress" }} />
        <Text fontSize={12} color="#ff9f0a" when={{ any: [{ path: "data.late", eq: true }, { path: "env.isStale", eq: true }] }}>
          {t("late")}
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
