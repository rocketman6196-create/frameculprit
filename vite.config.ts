/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
// @ts-expect-error type error without @types/node package
import process from "node:process";
const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(() => ({
  plugins: [react()],

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  //
  // 1. prevent Vite from obscuring rust errors
  clearScreen: false,
  // 2. tauri expects a fixed port, fail if that port is not available
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // 3. tell Vite to ignore watching `src-tauri` and the .NET sidecar
      ignored: ["**/src-tauri/**", "**/sensors/**"],
    },
  },
  build: {
    target: "es2022",
    // The in-game overlay is its own small page, so it doesn't load the dashboard's code.
    rollupOptions: {
      input: { main: "index.html", overlay: "overlay.html" },
    },
  },
  test: {
    // Component tests (.test.tsx) choose jsdom with a comment at their top; the rest run in Node.
    include: ["src/**/*.test.{ts,tsx}"],
  },
}));
