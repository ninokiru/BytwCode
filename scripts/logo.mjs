// scripts/logo.mjs — derive UI marks + favicon from the brand/logo.png master.
// Run: node scripts/logo.mjs   (needs sharp from devDependencies)
import sharp from "sharp";
import fs from "node:fs";
import path from "node:path";

const root = path.resolve(import.meta.dirname, "..");
const master = path.join(root, "brand", "logo.png");

const { data, info } = await sharp(master).ensureAlpha().raw().toBuffer({ resolveWithObject: true });
const { width, height } = info;

// alpha from darkness: ink (~L 8) -> 255, cream background (~L 245) -> 0.
// This keeps the antialiased edges of the mark intact.
const A_LO = 55;
const A_HI = 235;
const rgba = Buffer.alloc(width * height * 4);
let minX = width, minY = height, maxX = -1, maxY = -1;

for (let y = 0; y < height; y++) {
  for (let x = 0; x < width; x++) {
    const i = (y * width + x) * 4;
    const L = 0.299 * data[i] + 0.587 * data[i + 1] + 0.114 * data[i + 2];
    let a = Math.round(((A_HI - L) / (A_HI - A_LO)) * 255);
    a = a < 0 ? 0 : a > 255 ? 255 : a;
    rgba[i] = 0;
    rgba[i + 1] = 0;
    rgba[i + 2] = 0;
    rgba[i + 3] = a;
    if (a > 6) {
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
    }
  }
}
if (maxX < 0) throw new Error("no dark pixels found in brand/logo.png");

const box = { left: minX, top: minY, width: maxX - minX + 1, height: maxY - minY + 1 };
const side = Math.max(box.width, box.height);
const pad = Math.round(side * 0.06);
const canvas = side + pad * 2;
const left = pad + Math.floor((side - box.width) / 2);
const top = pad + Math.floor((side - box.height) / 2);

// square transparent canvas with the trimmed mark centered
const square = await sharp(rgba, { raw: { width, height, channels: 4 } })
  .extract(box)
  .extend({
    top,
    bottom: canvas - box.height - top,
    left,
    right: canvas - box.width - left,
    background: { r: 0, g: 0, b: 0, alpha: 0 },
  })
  .png()
  .toBuffer();

const black512 = await sharp(square).resize(512, 512, { fit: "fill" }).png().toBuffer();
const white512 = await sharp(square).negate({ alpha: false }).resize(512, 512, { fit: "fill" }).png().toBuffer();
const favicon64 = await sharp(black512).resize(64, 64, { fit: "fill" }).png().toBuffer();

const outs = [
  ["src/assets/bytw-mark.png", black512],
  ["src/assets/bytw-mark-light.png", white512],
  ["public/bytw.png", favicon64],
];
for (const [rel, buf] of outs) {
  const out = path.join(root, rel);
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(out, buf);
  console.log(`wrote ${rel} (${buf.length} bytes)`);
}
console.log(`mark bbox ${box.width}x${box.height} at ${box.left},${box.top} -> canvas ${canvas}`);
