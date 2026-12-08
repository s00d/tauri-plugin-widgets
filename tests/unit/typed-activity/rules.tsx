// The activity rules of typed layouts (ADR 0009) with one activity kit registered (docs.tsx):
// a positive use and a `@ts-expect-error` negative each. typed.test.tsx snapshots the first
// line of each hidden error (errors.txt).
import { Button, Progress, Spacer, Text, path, ref } from "tauri-plugin-widgets-api/jsx";
import { delivery } from "./docs";

// ── activities ──
export const a1 = delivery.template({
  title: "Driver {{data.driver}}",
  lockScreen: <Progress value={0} bind={{ value: "data.progress" }} when={{ path: "env.isStale", ne: true }} />,
  small: <Text>{ref("data.eta")}</Text>,
});
export const a2 = () => delivery.update("r1", { order: "#1", driver: "Ann", eta: 3, progress: 0.4, late: false });
// @ts-expect-error activity data is sent whole
export const aBad1 = () => delivery.update("r1", { eta: 3 });
// @ts-expect-error activities have no state
export const aBad2 = <Button set={{ x: 1 }}>x</Button>;
// @ts-expect-error activities have no state root
export const aBad3 = path("state.x");
// @ts-expect-error not a slot
export const aBad4 = delivery.template({ watch: <Spacer /> });

// ── activity `small` slot ──
export const a3 = delivery.template({ small: <Text when={{ path: "env.family", eq: "small" }}>{ref("data.driver")}</Text> });
// @ts-expect-error a slot takes an element
export const aBad6 = delivery.template({ small: "4 min" });
// @ts-expect-error not a slot
export const aBad7 = delivery.template({ smal: <Text>x</Text> });
