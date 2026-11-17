/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

const host = process.env.TAURI_DEV_HOST;
const testing = !!process.env.VITEST;

// Tauri expects a fixed port and must not have Vite hide Rust errors.
export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  // Under vitest, resolve Svelte's browser build (not its SSR build) so
  // components mount in jsdom.
  resolve: testing ? { conditions: ["browser"] } : undefined,
  server: {
    port: 1420,
    strictPort: true,
    host: host || "127.0.0.1",
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  test: {
    environment: "jsdom",
    include: ["src/**/*.{test,spec}.ts", "scripts/**/*.{test,spec}.ts"],
    setupFiles: ["scripts/harness/setup.ts"],
  },
});
