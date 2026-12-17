import { defineConfig } from "vitest/config";

export default defineConfig({
  test: { environment: "jsdom", include: ["**/*.test.{ts,tsx}"], exclude: ["node_modules", ".next", "out"] },
  resolve: { alias: { "@": new URL("./", import.meta.url).pathname } },
});
