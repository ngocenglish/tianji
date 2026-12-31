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
    target: "es2022",
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes("node_modules/three/")) return "vendor-three";
          return undefined;
        }
      }
    }
  }
});
