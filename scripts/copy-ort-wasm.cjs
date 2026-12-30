const fs = require("node:fs");
const path = require("node:path");

const srcDir = path.resolve(__dirname, "..", "node_modules", "onnxruntime-web", "dist");
const outDir = path.resolve(__dirname, "..", "dist", "renderer", "ort");

if (!fs.existsSync(srcDir)) {
  throw new Error(`Missing onnxruntime-web dist folder at ${srcDir}`);
}

fs.mkdirSync(outDir, { recursive: true });

const REQUIRED_FILES = [
  "ort-wasm-simd-threaded.asyncify.mjs",
  "ort-wasm-simd-threaded.asyncify.wasm",
  "ort-wasm-simd-threaded.mjs",
  "ort-wasm-simd-threaded.wasm"
];

let copied = 0;
for (const name of REQUIRED_FILES) {
  const src = path.join(srcDir, name);
  if (fs.existsSync(src)) {
    fs.copyFileSync(src, path.join(outDir, name));
    copied += 1;
  }
}

if (copied === 0) {
  throw new Error(`No ort-wasm*.{wasm,mjs} files found in ${srcDir}`);
}

console.log(`Copied ${copied} onnxruntime-web runtime assets to dist/renderer/ort/`);
