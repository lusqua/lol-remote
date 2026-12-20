// Generates assets/icon.ico (16/32/48 as BMP + 256 as PNG) and assets/icon.png, no dependencies.
// Usage: node scripts/make-icon.js
'use strict';
const zlib = require('zlib');
const fs = require('fs');
const path = require('path');

const GOLD = [216, 169, 74], DARK = [11, 18, 32], GREEN = [47, 191, 113];

// RGBA of a dark circle with a gold ring and a green "play" in the center
function draw(n) {
  const px = Buffer.alloc(n * n * 4);
  const c = (n - 1) / 2;
  const S = 4; // supersampling to smooth the edges
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    const acc = [0, 0, 0, 0];
    for (let sy = 0; sy < S; sy++) for (let sx = 0; sx < S; sx++) {
      const u = (x + (sx + 0.5) / S - 0.5 - c) / n, v = (y + (sy + 0.5) / S - 0.5 - c) / n;
      const d = Math.hypot(u, v);
      if (d > 0.47) continue;
      let col = d > 0.36 ? GOLD : DARK;
      if (u > -0.11 && u < 0.17 && Math.abs(v) < (0.17 - u) * 0.62) col = GREEN;
      acc[0] += col[0]; acc[1] += col[1]; acc[2] += col[2]; acc[3] += 1;
    }
    const i = (y * n + x) * 4;
    if (acc[3]) for (let k = 0; k < 3; k++) px[i + k] = Math.round(acc[k] / acc[3]);
    px[i + 3] = Math.round((acc[3] / (S * S)) * 255);
  }
  return px;
}

function png(n, rgba) {
  const raw = Buffer.alloc(n * (n * 4 + 1));
  for (let y = 0; y < n; y++) rgba.copy(raw, y * (n * 4 + 1) + 1, y * n * 4, (y + 1) * n * 4);
  const chunk = (type, data) => {
    const len = Buffer.alloc(4); len.writeUInt32BE(data.length);
    const td = Buffer.concat([Buffer.from(type), data]);
    const crc = Buffer.alloc(4); crc.writeUInt32BE(zlib.crc32(td) >>> 0);
    return Buffer.concat([len, td, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(n, 0); ihdr.writeUInt32BE(n, 4); ihdr[8] = 8; ihdr[9] = 6;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', ihdr), chunk('IDAT', zlib.deflateSync(raw)), chunk('IEND', Buffer.alloc(0))]);
}

function bmp(n, rgba) {
  const head = Buffer.alloc(40);
  head.writeUInt32LE(40, 0); head.writeInt32LE(n, 4); head.writeInt32LE(n * 2, 8);
  head.writeUInt16LE(1, 12); head.writeUInt16LE(32, 14);
  const xor = Buffer.alloc(n * n * 4);
  for (let y = 0; y < n; y++) for (let x = 0; x < n; x++) {
    const s = ((n - 1 - y) * n + x) * 4, d = (y * n + x) * 4; // bottom-up, BGRA
    xor[d] = rgba[s + 2]; xor[d + 1] = rgba[s + 1]; xor[d + 2] = rgba[s]; xor[d + 3] = rgba[s + 3];
  }
  const and = Buffer.alloc(Math.ceil(n / 32) * 4 * n);
  return Buffer.concat([head, xor, and]);
}

const sizes = [16, 32, 48, 256];
const images = sizes.map((n) => (n === 256 ? png(n, draw(n)) : bmp(n, draw(n))));
const dir = Buffer.alloc(6 + 16 * sizes.length);
dir.writeUInt16LE(1, 2); dir.writeUInt16LE(sizes.length, 4);
let offset = dir.length;
sizes.forEach((n, i) => {
  const e = 6 + i * 16;
  dir[e] = n % 256; dir[e + 1] = n % 256;
  dir.writeUInt16LE(1, e + 4); dir.writeUInt16LE(32, e + 6);
  dir.writeUInt32LE(images[i].length, e + 8); dir.writeUInt32LE(offset, e + 12);
  offset += images[i].length;
});
const out = path.join(__dirname, '..', 'assets');
fs.mkdirSync(out, { recursive: true });
fs.writeFileSync(path.join(out, 'icon.ico'), Buffer.concat([dir, ...images]));
fs.writeFileSync(path.join(out, 'icon.png'), images[images.length - 1]);
console.log('generated assets/icon.ico and assets/icon.png');
