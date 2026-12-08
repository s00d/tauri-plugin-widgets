// Several kits registered for the plain `/jsx` imports as a union (ADR 0009 "Registered
// context"): two widgets and one activity. The augmentation is global to a program, so it
// lives in its own tsconfig project; `typed-types` and `typed-activity` register one kit each,
// `jsx-types` none.
import { Text, defineActivity, defineWidget, type PathHandle, type WidgetElement } from "tauri-plugin-widgets-api/jsx";

export type Feed = { posts: { id: string; likes: number }[]; user?: { name: string } };

/** A widget of the explicit form: the declared type, not the initial value. */
export const feed = defineWidget<{ data: Feed; state: { sel?: string } }>()({
  data: { posts: [] },
  strings: { en: { likes: "Likes" } },
  templates: {
    post: (arg: PathHandle<{ id: string; likes: number }>): WidgetElement => <Text>{arg.id}</Text>,
  },
});

/** A widget with keys a path cannot spell (the resolver splits at `.`, a placeholder ends at `}}`). */
export const odd = defineWidget({
  data: { "a.b": 1, "x}}y": 2, ok: { "c.d": 3, e: 4 } },
  state: { on: false },
});

/** An activity: no state. */
export const ride = defineActivity({
  name: "ride",
  data: { driver: "", eta: 0, progress: 0 },
  strings: { en: { late: "Late" }, de: { late: "Spät" } },
  templates: {
    chip: (arg: PathHandle<{ label: string }>): WidgetElement => <Text>{arg.label}</Text>,
  },
});

declare module "tauri-plugin-widgets-api/jsx" {
  interface Register {
    widget: typeof feed | typeof odd | typeof ride;
  }
}
