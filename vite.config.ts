import { defineConfig } from "vite";

export default defineConfig({
  root: "src/renderer",
  base: "./",
  server: {
    port: 1420,
    strictPort: true
  },
  worker: {
    format: "es"
  },
  build: {
    outDir: "../../dist/renderer",
    emptyOutDir: true,
    target: "es2022"
  }
});
