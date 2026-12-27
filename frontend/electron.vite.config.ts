import { defineConfig } from "electron-vite";
import react from "@vitejs/plugin-react";
import { resolve } from "node:path";

export default defineConfig({
  main: {
    build: {
      minify: true,
      rollupOptions: {
        input: resolve("electron/main.ts"),
      },
    },
  },

  preload: {
    build: {
      minify: true,
      rollupOptions: {
        input: resolve("electron/preload.ts"),
        output: {
          format: "cjs",
          entryFileNames: "[name].cjs",
        },
      },
    },
  },

  renderer: {
    root: ".",
    plugins: [react()],
    build: {
      minify: true,
      rollupOptions: {
        input: resolve("index.html"),
      },
    },
  },
});
