import { defineConfig } from "vite";

export default defineConfig({
  root: "src/renderer",
  base: "./",
  worker: {
    format: "es"
  },
  build: {
    outDir: "../../dist/renderer",
    emptyOutDir: true,
    target: "es2022"
  }
});
