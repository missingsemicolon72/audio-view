// @ts-check
/**
 * Generates the placeholder app icon `src-tauri/icons/icon.ico`: a dark rounded square with five
 * cyan "equaliser" bars. Tauri needs an .ico to build on Windows; real artwork comes later.
 * The icon is drawn from code and stored as one 256x256 PNG inside an ICO container.
 *
 * Usage: node scripts/make-placeholder-icon.mjs
 */
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { crc32, deflateSync } from "node:zlib";

const SIZE = 256;
const CORNER_RADIUS = 48;
const BACKGROUND = [16, 19, 26, 255];
const BAR_COLOR = [0, 214, 255, 255];
/** Bar heights as a fraction of the icon height, left to right. */
const BAR_HEIGHTS = [0.3, 0.55, 0.8, 0.45, 0.65];
/** The tallest possible bar, as a fraction of the icon height. */
const BAR_MAX_HEIGHT = 0.7;
const BAR_WIDTH = 28;
const BAR_GAP = 16;

/** @returns {Uint8Array} RGBA pixels, row by row from the top */
function drawIcon() {
  const pixels = new Uint8Array(SIZE * SIZE * 4);
  const barsWidth = BAR_HEIGHTS.length * BAR_WIDTH + (BAR_HEIGHTS.length - 1) * BAR_GAP;
  const barsLeft = (SIZE - barsWidth) / 2;
  for (let y = 0; y < SIZE; y++) {
    for (let x = 0; x < SIZE; x++) {
      // Distance outside the rounded square's corner arcs; > 0 means transparent.
      const cx = Math.min(Math.max(x, CORNER_RADIUS), SIZE - 1 - CORNER_RADIUS);
      const cy = Math.min(Math.max(y, CORNER_RADIUS), SIZE - 1 - CORNER_RADIUS);
      if (Math.hypot(x - cx, y - cy) > CORNER_RADIUS) continue;

      let color = BACKGROUND;
      const slot = Math.floor((x - barsLeft) / (BAR_WIDTH + BAR_GAP));
      const inSlot = x - barsLeft - slot * (BAR_WIDTH + BAR_GAP);
      const height = BAR_HEIGHTS[slot];
      if (height !== undefined && inSlot >= 0 && inSlot < BAR_WIDTH) {
        const halfBar = (height * SIZE * BAR_MAX_HEIGHT) / 2;
        if (Math.abs(y - SIZE / 2) <= halfBar) color = BAR_COLOR;
      }
      pixels.set(color, (y * SIZE + x) * 4);
    }
  }
  return pixels;
}

/**
 * @param {string} type four-letter PNG chunk type
 * @param {Uint8Array} data
 * @returns {Buffer}
 */
function chunk(type, data) {
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const out = Buffer.alloc(body.length + 8);
  out.writeUInt32BE(data.length, 0);
  body.copy(out, 4);
  out.writeUInt32BE(crc32(body), body.length + 4);
  return out;
}

/** @param {Uint8Array} rgba @returns {Buffer} */
function encodePng(rgba) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(SIZE, 0);
  header.writeUInt32BE(SIZE, 4);
  header.set([8, 6, 0, 0, 0], 8); // 8-bit RGBA, no interlace
  const rowBytes = SIZE * 4;
  const raw = Buffer.alloc((rowBytes + 1) * SIZE); // each row starts with filter byte 0
  for (let y = 0; y < SIZE; y++) {
    raw.set(rgba.subarray(y * rowBytes, (y + 1) * rowBytes), y * (rowBytes + 1) + 1);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", header),
    chunk("IDAT", deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

/** @param {Buffer} png @returns {Buffer} an ICO file holding the single PNG image */
function wrapInIco(png) {
  const header = Buffer.alloc(22);
  header.writeUInt16LE(1, 2); // type: icon
  header.writeUInt16LE(1, 4); // one image
  // Width and height bytes stay 0, which ICO defines as 256.
  header.writeUInt16LE(1, 10); // colour planes
  header.writeUInt16LE(32, 12); // bits per pixel
  header.writeUInt32LE(png.length, 14);
  header.writeUInt32LE(header.length, 18); // image data starts right after the header
  return Buffer.concat([header, png]);
}

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const target = join(root, "src-tauri", "icons", "icon.ico");
mkdirSync(dirname(target), { recursive: true });
writeFileSync(target, wrapInIco(encodePng(drawIcon())));
console.log(`wrote ${target}`);
