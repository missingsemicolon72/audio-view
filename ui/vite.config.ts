import { defineConfig } from "vitest/config";

export default defineConfig({
  // Tauri's devUrl points here (T6), so a busy port must fail instead of hopping to another.
  // 127.0.0.1 keeps the dev server off the LAN (standing approval covers loopback only).
  server: { host: "127.0.0.1", port: 1420, strictPort: true },
  clearScreen: false,
  // WebView2 is Chromium, so there is no need to down-level the output.
  build: { target: "es2022" },
  test: { include: ["tests/**/*.test.ts"], environment: "node" },
});
