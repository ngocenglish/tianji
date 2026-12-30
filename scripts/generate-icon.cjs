const fs = require("node:fs");
const path = require("node:path");
const zlib = require("node:zlib");

// CRC32 table for PNG chunk encoding
const CRC_TABLE = new Uint32Array(256);
for (let n = 0; n < 256; n++) {
  let c = n;
  for (let k = 0; k < 8; k++) {
    c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  }
  CRC_TABLE[n] = c >>> 0;
}

function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type, data) {
  const typeBuf = Buffer.from(type, "ascii");
  const lenBuf = Buffer.alloc(4);
  lenBuf.writeUInt32BE(data.length, 0);
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([lenBuf, typeBuf, data, crcBuf]);
}

function encodePng(width, height, rgba) {
  const sig = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  ihdr[10] = 0;
  ihdr[11] = 0;
  ihdr[12] = 0;

  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y++) {
    raw[y * (stride + 1)] = 0;
    rgba.copy(raw, y * (stride + 1) + 1, y * stride, y * stride + stride);
  }
  const idat = zlib.deflateSync(raw, { level: 9 });
  return Buffer.concat([
    sig,
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", idat),
    pngChunk("IEND", Buffer.alloc(0))
  ]);
}

function clampByte(v) {
  return v < 0 ? 0 : v > 255 ? 255 : Math.round(v);
}

function blendPixel(rgba, size, x, y, r, g, b, a) {
  if (x < 0 || y < 0 || x >= size || y >= size || a <= 0) return;
  const i = (y * size + x) * 4;
  const srcA = Math.min(1, a);
  const dstA = rgba[i + 3] / 255;
  const outA = srcA + dstA * (1 - srcA);
  if (outA <= 0) return;
  rgba[i] = clampByte((r * srcA + rgba[i] * dstA * (1 - srcA)) / outA);
  rgba[i + 1] = clampByte((g * srcA + rgba[i + 1] * dstA * (1 - srcA)) / outA);
  rgba[i + 2] = clampByte((b * srcA + rgba[i + 2] * dstA * (1 - srcA)) / outA);
  rgba[i + 3] = clampByte(outA * 255);
}

/** Smooth procedural grain for Xuan paper texture */
function paperGrain(x, y) {
  const s = Math.sin(x * 12.9898 + y * 78.233) * 43758.5453;
  return (s - Math.floor(s)) - 0.5;
}

function renderInkWashIcon(size) {
  const rgba = Buffer.alloc(size * size * 4);
  const half = size / 2;
  const scale = size / 256;
  const aa = Math.max(0.85, 1.4 / Math.max(0.5, scale));

  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const dx = x + 0.5 - half;
      const dy = y + 0.5 - half;
      const r = Math.hypot(dx, dy);
      const rn = r / half;
      const angle = Math.atan2(dy, dx); // -PI..PI

      // 1. Soft outer ink-mist drop shadow
      if (rn < 1.0 && rn > 0.88) {
        const t = 1 - (rn - 0.88) / 0.12;
        blendPixel(rgba, size, x, y, 24, 24, 24, t * t * 0.22);
      }

      // 2. Warm Xuan rice paper circular disc (#F5EFE4 -> #E4DBCB)
      const discAlpha = Math.max(0, Math.min(1, ((0.93 - rn) * half) / aa));
      if (discAlpha > 0) {
        const edgeShade = Math.pow(Math.min(1, rn / 0.93), 2.1);
        const grain = paperGrain(x, y) * 4;
        const pr = 245 - edgeShade * 18 + grain;
        const pg = 239 - edgeShade * 20 + grain;
        const pb = 228 - edgeShade * 25 + grain;
        blendPixel(rgba, size, x, y, pr, pg, pb, discAlpha);

        // 3. Soft diluted ink-wash mist ring inside edge
        const mistDist = Math.abs(rn - 0.67);
        if (mistDist < 0.16) {
          const wave = 0.65 + 0.35 * Math.sin(angle * 3 + 0.8);
          const ma = Math.pow(1 - mistDist / 0.16, 2) * 0.14 * wave;
          blendPixel(rgba, size, x, y, 42, 46, 48, ma * discAlpha);
        }

        // 4. Subtle celadon mountain-mist sweep along bottom arc
        if (dy > half * 0.08) {
          const ridge = half * 0.36 + Math.sin(dx * 0.032 / scale) * half * 0.09 + Math.cos(dx * 0.015 / scale) * half * 0.05;
          if (dy > ridge) {
            const depth = Math.min(1, (dy - ridge) / (half * 0.45));
            blendPixel(rgba, size, x, y, 52, 74, 74, (1 - depth * 0.4) * 0.14 * discAlpha);
          }
        }
      }

      // 5. Organic Enso calligraphic ink-wash brush stroke ring
      // Gap near upper-right (~ -0.65 rad)
      let normA = (angle + 0.65 + Math.PI * 2) % (Math.PI * 2); // 0..2PI starting at gap
      const gapSize = 0.42;
      if (normA > gapSize) {
        const progress = (normA - gapSize) / (Math.PI * 2 - gapSize); // 0..1 along stroke
        // Natural brush taper at start & dry-brush tail at end
        const taper =
          Math.min(1, progress / 0.14) *
          Math.min(1, (1 - progress) / 0.22);
        const swell = 0.68 + 0.45 * Math.sin(progress * Math.PI * 1.15);
        const targetR = 0.72 + Math.sin(angle * 2.0 + 0.4) * 0.018;
        const brushDist = Math.abs(rn - targetR) * half;
        const brushW = Math.max(1.1, 18 * scale * (0.28 + 0.72 * taper) * swell);
        if (brushDist < brushW * 0.5 + aa) {
          const strokeA = Math.max(
            0,
            Math.min(1, (brushW * 0.5 + aa * 0.5 - brushDist) / aa)
          );
          const inkTone = 22 + (1 - taper) * 32;
          blendPixel(rgba, size, x, y, inkTone, inkTone, inkTone - 2, strokeA * (0.78 + 0.2 * taper));
        }
      }

      // 6. Central Cinnabar red square chop seal (#B83227) evoking 天机
      const ax = Math.abs(dx) / half;
      const ay = Math.abs(dy) / half;
      const sealHalf = 0.27;
      const cornerRad = 0.04;
      const qx = Math.max(0, ax - (sealHalf - cornerRad));
      const qy = Math.max(0, ay - (sealHalf - cornerRad));
      const sealSdf = (Math.hypot(qx, qy) - cornerRad) * half;
      const sealAlpha = Math.max(0, Math.min(1, (0.5 - sealSdf) / aa));
      if (sealAlpha > 0) {
        const g = paperGrain(x * 1.3, y * 1.3) * 10;
        blendPixel(rgba, size, x, y, 184 + g, 50 + g * 0.4, 39 + g * 0.3, sealAlpha);

        // Delicate ivory carved border inside seal
        const innerDist = Math.max(ax, ay);
        const borderBand = Math.abs(innerDist - 0.225) * half;
        const lineW = Math.max(0.8, 3.2 * scale);
        if (borderBand < lineW * 0.5 + aa * 0.5) {
          const ba = Math.max(0, Math.min(1, (lineW * 0.5 - borderBand) / aa + 0.5));
          blendPixel(rgba, size, x, y, 246, 240, 228, ba * 0.85);
        }

        // Refined calligraphic 天 glyph inside the red chop seal
        const ny = dy / half;
        const nx = dx / half;
        const strokeH = Math.max(0.014, 0.02 * (1 / Math.max(0.75, scale * 0.9)));
        // Shorter upper bar
        const topBar = Math.abs(ny + 0.095) < strokeH * 0.92 && Math.abs(nx) < 0.105;
        // Wider lower horizontal bar
        const midBar = Math.abs(ny + 0.012) < strokeH * 1.05 && Math.abs(nx) < 0.148;
        // Straight upper stem from top bar to mid bar
        const stem = Math.abs(nx) < strokeH * 0.95 && ny >= -0.095 && ny <= -0.005;
        // Graceful curved sweeping legs branching smoothly from the center below mid bar
        let leftLeg = false;
        let rightLeg = false;
        if (ny >= -0.015 && ny <= 0.142) {
          const t = Math.max(0, Math.min(1, (ny + 0.015) / 0.157));
          const sweepX = 0.142 * Math.pow(t, 1.28);
          const legW = strokeH * (1.05 - t * 0.35);
          leftLeg = Math.abs(nx + sweepX) < legW;
          rightLeg = Math.abs(nx - sweepX) < legW;
        }
        if (topBar || midBar || stem || leftLeg || rightLeg) {
          blendPixel(rgba, size, x, y, 247, 242, 232, 0.95 * sealAlpha);
        }
      }
    }
  }

  return rgba;
}

function rgbaToBmpDib(size, rgba) {
  const headerSize = 40;
  const xorSize = size * size * 4;
  const andRowBytes = Math.ceil(size / 32) * 4;
  const andSize = andRowBytes * size;
  const buf = Buffer.alloc(headerSize + xorSize + andSize);

  buf.writeUInt32LE(headerSize, 0);
  buf.writeInt32LE(size, 4);
  buf.writeInt32LE(size * 2, 8);
  buf.writeUInt16LE(1, 12);
  buf.writeUInt16LE(32, 14);
  buf.writeUInt32LE(0, 16);
  buf.writeUInt32LE(xorSize + andSize, 20);

  let offset = headerSize;
  for (let y = size - 1; y >= 0; y--) {
    for (let x = 0; x < size; x++) {
      const si = (y * size + x) * 4;
      buf[offset] = rgba[si + 2];
      buf[offset + 1] = rgba[si + 1];
      buf[offset + 2] = rgba[si];
      buf[offset + 3] = rgba[si + 3];
      offset += 4;
    }
  }

  for (let y = size - 1; y >= 0; y--) {
    for (let x = 0; x < size; x++) {
      const si = (y * size + x) * 4;
      if (rgba[si + 3] === 0) {
        const byteIdx = offset + Math.floor(x / 8);
        const bitIdx = 7 - (x % 8);
        buf[byteIdx] |= 1 << bitIdx;
      }
    }
    offset += andRowBytes;
  }

  return buf;
}

function encodeIco(entries) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(entries.length, 4);

  const dir = Buffer.alloc(entries.length * 16);
  let dataOffset = 6 + dir.length;

  const chunks = [];
  entries.forEach((entry, idx) => {
    const off = idx * 16;
    dir[off] = entry.size >= 256 ? 0 : entry.size;
    dir[off + 1] = entry.size >= 256 ? 0 : entry.size;
    dir[off + 2] = 0;
    dir[off + 3] = 0;
    dir.writeUInt16LE(1, off + 4);
    dir.writeUInt16LE(32, off + 6);
    dir.writeUInt32LE(entry.data.length, off + 8);
    dir.writeUInt32LE(dataOffset, off + 12);
    dataOffset += entry.data.length;
    chunks.push(entry.data);
  });

  return Buffer.concat([header, dir, ...chunks]);
}

function main() {
  const outDir = path.resolve(__dirname, "..", "build");
  fs.mkdirSync(outDir, { recursive: true });

  const rgba16 = renderInkWashIcon(16);
  const rgba32 = renderInkWashIcon(32);
  const rgba48 = renderInkWashIcon(48);
  const rgba256 = renderInkWashIcon(256);

  const png256 = encodePng(256, 256, rgba256);
  fs.writeFileSync(path.join(outDir, "icon.png"), png256);

  const ico = encodeIco([
    { size: 16, data: rgbaToBmpDib(16, rgba16) },
    { size: 32, data: rgbaToBmpDib(32, rgba32) },
    { size: 48, data: rgbaToBmpDib(48, rgba48) },
    { size: 256, data: png256 }
  ]);
  fs.writeFileSync(path.join(outDir, "icon.ico"), ico);

  console.log(`Generated Thủy Mặc build/icon.png (${png256.length} bytes) and build/icon.ico (${ico.length} bytes)`);
}

main();
