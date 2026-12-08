// docs:lint (scripts/src/commands/docs-lint.ts) on made-up pages: what it lets through and what it refuses.
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { checkSnippets, type Doc } from "../../scripts/src/commands/docs-lint";

const ROOT = join(__dirname, "../..");
const page = (name: string, ...fences: string[]): Doc => ({
  file: join(ROOT, "docs/content", `${name}.md`),
  text: fences.map((code) => "```tsx\n" + code + "\n```\n").join("\n"),
});

describe("docs:lint fences", () => {
  // Given a fence calling the deprecated positional form and one calling the options form,
  // When the fences are checked,
  // Then only the positional call is reported, as deprecated, at its line in the page.
  it("a deprecated signature fails the lint", () => {
    const docs = [
      page("old", `import { setItems } from "tauri-plugin-widgets-api";\nawait setItems("k", "v", "group.x");`),
      page("new", `import { setItems } from "tauri-plugin-widgets-api";\nawait setItems("k", "v", { group: "group.x" });`),
    ];
    const { errors } = checkSnippets(ROOT, docs);
    expect(errors).toHaveLength(1);
    expect(errors[0]).toMatch(/old\.md:3: .*deprecated/);
  });

  // Given a page that registers a kit (`declare module … Register`) and another page using plain
  // `/jsx` imports with a path that kit does not have,
  // When the fences are checked,
  // Then the other page stays untyped (no error): a registration is checked with its own page only.
  it("a Register augmentation stays on its page", () => {
    const docs = [
      page(
        "register",
        `import { defineWidget } from "tauri-plugin-widgets-api/jsx";
export const order = defineWidget({ data: { eta: 0 } });
declare module "tauri-plugin-widgets-api/jsx" {
  interface Register { widget: typeof order }
}`,
        `import { ref } from "tauri-plugin-widgets-api/jsx";\nexport const eta = ref("data.eta");`,
      ),
      page("plain", `import { ref } from "tauri-plugin-widgets-api/jsx";\nexport const other = ref("data.other");`),
    ];
    expect(checkSnippets(ROOT, docs).errors).toEqual([]);
  });

  // Given the registering page alone with a path its kit lacks,
  // When the fences are checked,
  // Then that path is an error: the page's own fences do see the registration.
  it("a registered page is checked against its kit", () => {
    const docs = [
      page(
        "register",
        `import { defineWidget } from "tauri-plugin-widgets-api/jsx";
export const order = defineWidget({ data: { eta: 0 } });
declare module "tauri-plugin-widgets-api/jsx" {
  interface Register { widget: typeof order }
}`,
        `import { ref } from "tauri-plugin-widgets-api/jsx";\nexport const bad = ref("data.nope");`,
      ),
    ];
    const { errors } = checkSnippets(ROOT, docs);
    expect(errors.length).toBeGreaterThan(0);
    expect(errors[0]).toMatch(/register\.md:\d+: /);
  });
});
