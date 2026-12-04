// The project's one widget, registered for the plain `/jsx` imports (ADR 0009 "Registered
// context"). The augmentation is global to a program, so it lives in its own tsconfig
// project; `typed-types` and `jsx-types` stay unregistered.
import { defineWidget, type PathHandle } from "tauri-plugin-widgets-api/jsx";

export type Item = { title: string; ok: boolean; tags: string[] };

export const order = defineWidget({
  data: { eta: "12m", done: 0.6, progress: 0, count: 3, status: "open" as "open" | "closed", items: [] as Item[] },
  state: { expanded: false, n: 0 },
  strings: { en: { arriving: "Arriving", only: "en" }, ru: { arriving: "Едет" } },
  templates: {
    // Inside the declaration use the kit's own components (`ui`): the plain ones would
    // read `typeof order` while it is being inferred.
    row: (arg: PathHandle<{ title: string; p: number }>, { Text }) => <Text>{arg.title}</Text>,
  },
});

declare module "tauri-plugin-widgets-api/jsx" {
  interface Register {
    widget: typeof order;
  }
}
