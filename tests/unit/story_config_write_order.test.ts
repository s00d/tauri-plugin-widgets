// Story: writes of one widget land in the order the page made them. Each `set_widget_config`
// is an async command, so two in flight could finish out of order: a live tick sent just
// before a new preset (Music at 0.2 s, then Crypto) overwrote the preset for good (Linux VM
// device pass). Given a write still unanswered, When the page writes that widget again,
// Then the second command is sent only after the first is answered; another widget waits
// for nothing.
import { afterEach, expect, it } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import * as api from "../../guest-js/index";

(globalThis as { window?: unknown }).window ??= globalThis;

afterEach(() => clearMocks());

const cfg = (content: string) => ({ small: { type: "text", content } }) as api.WidgetConfig;

it("a widget's writes reach the plugin in call order, one at a time", async () => {
  const sent: string[] = [];
  const answers: Array<() => void> = [];
  mockIPC((cmd, args) => {
    if (!cmd.endsWith("|set_widget_config")) return null;
    const a = args as { widgetId: string; config: { small: { content: string } } };
    sent.push(`${a.widgetId}:${a.config.small.content}`);
    return new Promise((resolve) => answers.push(() => resolve({})));
  });

  const tick = api.setWidgetConfig(cfg("music"), { widgetId: "w" });
  const preset = api.setWidgetConfig(cfg("crypto"), { widgetId: "w" });
  const other = api.setWidgetConfig(cfg("clock"), { widgetId: "other" });
  await new Promise((r) => setTimeout(r, 0));
  expect(sent).toEqual(["w:music", "other:clock"]);

  answers.shift()!();
  await tick;
  await new Promise((r) => setTimeout(r, 0));
  expect(sent).toEqual(["w:music", "other:clock", "w:crypto"]);

  answers.splice(0).forEach((answer) => answer());
  await Promise.all([preset, other]);
});

it("a failed write does not hold back the next one", async () => {
  let n = 0;
  mockIPC((cmd) => {
    if (!cmd.endsWith("|set_widget_config")) return null;
    if (n++ === 0) return Promise.reject(new Error("native failure"));
    return {};
  });
  await expect(api.setWidgetConfig(cfg("a"), { widgetId: "w" })).rejects.toThrow("native failure");
  await expect(api.setWidgetConfig(cfg("b"), { widgetId: "w" })).resolves.toEqual({});
});
