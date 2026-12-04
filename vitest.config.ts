import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

const guestJs = fileURLToPath(new URL("./guest-js/", import.meta.url));

export default defineConfig({
  // JSX tests compile against the package source, not dist-js.
  oxc: { jsx: { runtime: "automatic", importSource: "tauri-plugin-widgets-api" } },
  resolve: {
    alias: [{ find: /^tauri-plugin-widgets-api\/(jsx-runtime|jsx-dev-runtime|jsx)$/, replacement: `${guestJs}$1.ts` }],
  },
  test: {
    include: ["tests/unit/**/*.test.{ts,tsx}"],
    environment: "node",
    globalSetup: ["tests/unit/global-setup.ts"],
  },
});
