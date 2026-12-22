/**
 * Builds the web and AppKit versions of Chord Symbols: `bun build.ts`.
 *
 * The font holds one symbol, so its tables are written here instead of through a font library.
 * Formats: https://learn.microsoft.com/typography/opentype/spec and https://www.w3.org/TR/WOFF2.
 */
import { brotliCompressSync, constants } from "node:zlib";

type Point = { x: number; y: number; onCurve: boolean };

const FAMILY = "Chord Symbols";
const POSTSCRIPT_NAME = "ChordSymbols-Regular";
const CAPS_SPACE = 0xe000;
const UNITS_PER_EM = 1000;
const ADVANCE = 1000;
const ASCENT = 950;
const DESCENT = -50;

/** Collects contours of straight lines and quadratic curves, as TrueType stores them. */
class Pen {
  readonly contours: Point[][] = [];

  moveTo(x: number, y: number) {
    this.contours.push([{ x, y, onCurve: true }]);
  }

  lineTo(x: number, y: number) {
    this.contours.at(-1)!.push({ x, y, onCurve: true });
  }

  curveTo(controlX: number, controlY: number, x: number, y: number) {
    this.contours
      .at(-1)!
      .push({ x: controlX, y: controlY, onCurve: false }, { x, y, onCurve: true });
  }

  /** Ends the contour, which TrueType closes itself: a last point on the first is left out. */
  close() {
    const contour = this.contours.at(-1)!;
    const [first, last] = [contour[0]!, contour.at(-1)!];
    if (last.onCurve && last.x === first.x && last.y === first.y) contour.pop();
  }
}

function capsSpace() {
  const pen = new Pen();
  const [stemLeft, stemRight] = [310, 690];
  const arrowBottom = 280;
  const gap = 120;
  const stroke = 76;

  // Caps Lock arrow, with a counter wound in the opposite direction.
  pen.moveTo(stemLeft + 24, arrowBottom);
  pen.curveTo(stemLeft, arrowBottom, stemLeft, arrowBottom + 24);
  pen.lineTo(stemLeft, 468);
  pen.curveTo(stemLeft, 480, stemLeft - 12, 480);
  pen.lineTo(190, 480);
  pen.curveTo(156, 480, 180, 504);
  pen.lineTo(482, 806);
  pen.curveTo(500, 824, 518, 806);
  pen.lineTo(820, 504);
  pen.curveTo(844, 480, 810, 480);
  pen.lineTo(stemRight + 12, 480);
  pen.curveTo(stemRight, 480, stemRight, 468);
  pen.lineTo(stemRight, arrowBottom + 24);
  pen.curveTo(stemRight, arrowBottom, stemRight - 24, arrowBottom);
  pen.close();

  pen.moveTo(stemLeft + stroke, arrowBottom + stroke);
  pen.lineTo(stemRight - stroke, arrowBottom + stroke);
  pen.lineTo(stemRight - stroke, 544);
  pen.curveTo(stemRight - stroke, 556, stemRight - stroke + 12, 556);
  pen.lineTo(639, 556);
  pen.curveTo(652, 556, 643, 565);
  pen.lineTo(507, 701);
  pen.curveTo(500, 708, 493, 701);
  pen.lineTo(357, 565);
  pen.curveTo(348, 556, 361, 556);
  pen.lineTo(stemLeft + stroke - 12, 556);
  pen.curveTo(stemLeft + stroke, 556, stemLeft + stroke, 544);
  pen.close();

  // Spacebar. The inside walls and floor use the same clearance from the stem.
  const left = stemLeft - gap;
  const right = stemRight + gap;
  const floor = arrowBottom - gap;
  const end = arrowBottom + gap;
  const capRadius = stroke / 2;
  const corner = 20;

  pen.moveTo(left - stroke, end - capRadius);
  pen.curveTo(left - stroke, end, left - capRadius, end);
  pen.curveTo(left, end, left, end - capRadius);
  pen.lineTo(left, floor + corner);
  pen.curveTo(left, floor, left + corner, floor);
  pen.lineTo(right - corner, floor);
  pen.curveTo(right, floor, right, floor + corner);
  pen.lineTo(right, end - capRadius);
  pen.curveTo(right, end, right + capRadius, end);
  pen.curveTo(right + stroke, end, right + stroke, end - capRadius);
  pen.lineTo(right + stroke, floor - stroke + 44);
  pen.curveTo(right + stroke, floor - stroke, right + stroke - 44, floor - stroke);
  pen.lineTo(left - stroke + 44, floor - stroke);
  pen.curveTo(left - stroke, floor - stroke, left - stroke, floor - stroke + 44);
  pen.close();
  return pen.contours;
}

const u8 = (...values: number[]) => Buffer.from(values);
const u16 = (...values: number[]) =>
  Buffer.concat(values.map((value) => u8((value >> 8) & 255, value & 255)));
const u32 = (...values: number[]) =>
  Buffer.concat(values.map((value) => u16(Math.floor(value / 0x10000), value % 0x10000)));
const pad = (bytes: Buffer, multiple: number) =>
  Buffer.concat([bytes, Buffer.alloc((multiple - (bytes.length % multiple)) % multiple)]);

/** Each point as its distance from the one before it. */
function deltas(contours: Point[][]) {
  let [x, y] = [0, 0];
  return contours.flat().map((point) => {
    const delta = { dx: point.x - x, dy: point.y - y, onCurve: point.onCurve };
    ({ x, y } = point);
    return delta;
  });
}

function bounds(contours: Point[][]) {
  const points = contours.flat();
  const xs = points.map(({ x }) => x);
  const ys = points.map(({ y }) => y);
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)] as const;
}

/** A glyph as TrueType stores it, with repeated flags and short coordinates packed. */
function glyfEntry(contours: Point[][]) {
  const flags: number[] = [];
  const coordinates: [Buffer[], Buffer[]] = [[], []];
  for (const { dx, dy, onCurve } of deltas(contours)) {
    let flag = onCurve ? 1 : 0;
    for (const [axis, delta] of [dx, dy].entries()) {
      const [short, sameOrPositive] = [2 << axis, 16 << axis];
      if (delta === 0) flag |= sameOrPositive;
      else if (Math.abs(delta) < 256) {
        flag |= short | (delta > 0 ? sameOrPositive : 0);
        coordinates[axis]!.push(u8(Math.abs(delta)));
      } else coordinates[axis]!.push(u16(delta));
    }
    flags.push(flag);
  }

  const packed: number[] = [];
  for (let at = 0; at < flags.length;) {
    let repeats = 0;
    while (flags[at + repeats + 1] === flags[at] && repeats < 255) repeats++;
    // Two in a row take two bytes either way.
    if (repeats > 1) packed.push(flags[at]! | 8, repeats);
    else for (let copy = 0; copy <= repeats; copy++) packed.push(flags[at]!);
    at += repeats + 1;
  }

  let end = -1;
  const ends = contours.map((contour) => (end += contour.length));
  return Buffer.concat([
    u16(contours.length, ...bounds(contours), ...ends, 0),
    Buffer.from(packed),
    ...coordinates[0],
    ...coordinates[1],
  ]);
}

function buildTables(contours: Point[][]) {
  const [xMin, yMin, xMax, yMax] = bounds(contours);
  const glyf = pad(glyfEntry(contours), 2);
  const names = [
    [1, FAMILY],
    [2, "Regular"],
    [3, `${FAMILY} Regular 1.0`],
    [5, "Version 1.0"],
    [6, POSTSCRIPT_NAME],
  ] as const;
  // Every name twice: for the Macintosh platform in Roman, and for Windows in UTF-16.
  const records = [
    ...names.map(([id, text]) => ({ platform: [1, 0, 0], id, bytes: Buffer.from(text, "latin1") })),
    ...names.map(([id, text]) => ({
      platform: [3, 1, 0x409],
      id,
      bytes: Buffer.from(text, "utf16le").swap16(),
    })),
  ];
  let nameOffset = 0;
  const nameRecords = records.map(({ platform, id, bytes }) => {
    const record = u16(...platform, id, bytes.length, nameOffset);
    nameOffset += bytes.length;
    return record;
  });
  // One segment for the symbol and the closing one every format 4 table needs.
  const cmap = u16(
    4,
    32,
    0,
    4,
    4,
    1,
    0,
    CAPS_SPACE,
    0xffff,
    0,
    CAPS_SPACE,
    0xffff,
    0x10000 - CAPS_SPACE + 1,
    1,
    0,
    0,
  );
  const capsSpaceName = Buffer.from("capsSpace");

  // In the order of their tags, which the table directory has to be in.
  return new Map<string, Buffer>([
    [
      "OS/2",
      Buffer.concat([
        u16(3, ADVANCE, 400, 5, 4),
        Buffer.alloc(36),
        // Holds characters from the Private Use Area.
        u32(0x10000000),
        Buffer.alloc(8),
        // No vendor: "????"
        Buffer.from("????"),
        u16(0, CAPS_SPACE, CAPS_SPACE, ASCENT, DESCENT, 0, ASCENT, -DESCENT),
        Buffer.alloc(12),
        u16(0, 0x20, 0),
      ]),
    ],
    ["cmap", Buffer.concat([u16(0, 2, 0, 3), u32(20), u16(3, 1), u32(20), cmap])],
    ["glyf", glyf],
    [
      "head",
      Buffer.concat([
        // The font's checksum, the third number, is filled in once the whole file is known.
        u32(0x00010000, 0x00010000, 0, 0x5f0f3cf5),
        u16(3, UNITS_PER_EM),
        // Created and modified: 1970, counted from 1904, so every build gives the same file.
        u32(0, 2082844800, 0, 2082844800),
        u16(xMin, yMin, xMax, yMax, 0, 3, 2, 0, 0),
      ]),
    ],
    [
      "hhea",
      Buffer.concat([
        u32(0x00010000),
        u16(ASCENT, DESCENT, 0, ADVANCE, xMin, ADVANCE - xMax, xMax, 1, 0, 0),
        Buffer.alloc(10),
        u16(1),
      ]),
    ],
    // The empty glyph's advance, which both share, then a left side bearing for each.
    ["hmtx", u16(ADVANCE, 0, xMin)],
    ["loca", u16(0, 0, glyf.length / 2)],
    [
      "maxp",
      Buffer.concat([
        u32(0x00010000),
        u16(2, contours.flat().length, contours.length, 0, 0, 2),
        Buffer.alloc(16),
      ]),
    ],
    [
      "name",
      Buffer.concat([
        u16(0, records.length, 6 + 12 * records.length),
        ...nameRecords,
        ...records.map(({ bytes }) => bytes),
      ]),
    ],
    [
      "post",
      Buffer.concat([
        u32(0x00020000),
        Buffer.alloc(28),
        // .notdef is standard name 0. The 258 standard names come before a font's own.
        u16(2, 0, 258),
        u8(capsSpaceName.length),
        capsSpaceName,
      ]),
    ],
  ]);
}

function checksum(bytes: Buffer) {
  const padded = pad(bytes, 4);
  let sum = 0;
  for (let at = 0; at < padded.length; at += 4) sum = (sum + padded.readUInt32BE(at)) % 2 ** 32;
  return sum;
}

/** The order the tables are stored in, which the specification recommends for speed. */
const TTF_ORDER = ["head", "hhea", "maxp", "OS/2", "hmtx", "cmap", "loca", "glyf", "name", "post"];

function sfnt(tables: Map<string, Buffer>, order: string[]) {
  const power = Math.floor(Math.log2(tables.size));
  const searchRange = 16 * 2 ** power;
  const header = Buffer.concat([
    u32(0x00010000),
    u16(tables.size, searchRange, power, tables.size * 16 - searchRange),
  ]);
  let offset = header.length + 16 * tables.size;
  const offsets = new Map(
    order.map((tag) => {
      const at = offset;
      offset += pad(tables.get(tag)!, 4).length;
      return [tag, at] as const;
    }),
  );
  const directory = [...tables].map(([tag, bytes]) => {
    // The font's own checksum doesn't count towards that of the table it is in.
    const counted = tag === "head" ? Buffer.from(bytes).fill(0, 8, 12) : bytes;
    return Buffer.concat([
      Buffer.from(tag),
      u32(checksum(counted), offsets.get(tag)!, bytes.length),
    ]);
  });
  return Buffer.concat([header, ...directory, ...order.map((tag) => pad(tables.get(tag)!, 4))]);
}

/** Fills in the font's checksum, which depends on where its tables are. */
function withFontChecksum(tables: Map<string, Buffer>, order: string[]) {
  const head = Buffer.from(tables.get("head")!);
  head.writeUInt32BE((2 ** 33 + 0xb1b0afba - checksum(sfnt(tables, order))) % 2 ** 32, 8);
  return new Map([...tables, ["head", head]]);
}

/** WOFF2's own packing of a point: a flag that says how many bits its distance takes. */
function triplet({ dx, dy, onCurve }: ReturnType<typeof deltas>[number]) {
  const [x, y] = [Math.abs(dx), Math.abs(dy)];
  const curve = onCurve ? 0 : 128;
  const [xSign, ySign] = [dx < 0 ? 0 : 1, dy < 0 ? 0 : 1];
  const signs = xSign + 2 * ySign;
  if (dx === 0 && y < 1280) return [curve + ((y & 0xf00) >> 7) + ySign, u8(y & 255)] as const;
  if (dy === 0 && x < 1280) return [curve + 10 + ((x & 0xf00) >> 7) + xSign, u8(x & 255)] as const;
  if (x < 65 && y < 65)
    return [
      curve + 20 + ((x - 1) & 0x30) + (((y - 1) & 0x30) >> 2) + signs,
      u8((((x - 1) & 15) << 4) | ((y - 1) & 15)),
    ] as const;
  if (x < 769 && y < 769)
    return [
      curve + 84 + 12 * (((x - 1) & 0x300) >> 8) + (((y - 1) & 0x300) >> 6) + signs,
      u8((x - 1) & 255, (y - 1) & 255),
    ] as const;
  if (x < 4096 && y < 4096)
    return [curve + 120 + signs, u8(x >> 4, ((x & 15) << 4) | (y >> 8), y & 255)] as const;
  return [curve + 124 + signs, u16(x, y)] as const;
}

/** The glyphs as WOFF2 stores them, in one stream for each kind of value. */
function transformedGlyf(contours: Point[][]) {
  const points = deltas(contours).map(triplet);
  const streams = [
    // The empty .notdef, then the symbol.
    u16(0, contours.length),
    // Contours this small take one byte each.
    u8(...contours.map((contour) => contour.length)),
    u8(...points.map(([flag]) => flag)),
    // The points, then the length of the instructions: none.
    Buffer.concat([...points.map(([, bytes]) => bytes), u8(0)]),
    // Composite glyphs: none.
    Buffer.alloc(0),
    // Which glyphs have a box that doesn't follow from their points: none.
    Buffer.alloc(4),
    // Instructions: none.
    Buffer.alloc(0),
  ];
  return Buffer.concat([u16(0, 0, 2, 0), u32(...streams.map(({ length }) => length)), ...streams]);
}

/** The numbers WOFF2 knows these tables by. */
const WOFF2_TAGS: Record<string, number> = {
  cmap: 0,
  head: 1,
  hhea: 2,
  hmtx: 3,
  maxp: 4,
  name: 5,
  "OS/2": 6,
  post: 7,
  glyf: 10,
  loca: 11,
};

function base128(value: number) {
  const bytes = [value & 127];
  while ((value >>= 7)) bytes.unshift((value & 127) | 128);
  return Buffer.from(bytes);
}

function woff2(source: Map<string, Buffer>, contours: Point[][]) {
  const order = [...source.keys()];
  // Bit 11 says the font has been through a lossless change, as this one's `glyf` is.
  const head = Buffer.from(source.get("head")!);
  head.writeUInt16BE(head.readUInt16BE(16) | (1 << 11), 16);
  const tables = withFontChecksum(new Map([...source, ["head", head]]), order);

  // `loca` follows from `glyf`, so nothing of it is stored.
  const transformed = new Map([
    ["glyf", transformedGlyf(contours)],
    ["loca", Buffer.alloc(0)],
  ]);
  const directory = [...tables].map(([tag, bytes]) => {
    const stored = transformed.get(tag);
    return Buffer.concat([
      u8(WOFF2_TAGS[tag]!),
      base128(bytes.length),
      ...(stored ? [base128(stored.length)] : []),
    ]);
  });
  const data = Buffer.concat([...tables].map(([tag, bytes]) => transformed.get(tag) ?? bytes));
  const compressed = brotliCompressSync(data, {
    params: {
      [constants.BROTLI_PARAM_MODE]: constants.BROTLI_MODE_FONT,
      [constants.BROTLI_PARAM_QUALITY]: 11,
    },
  });
  const entries = Buffer.concat(directory);
  const file = pad(Buffer.concat([entries, compressed]), 4);
  return Buffer.concat([
    Buffer.from("wOF2"),
    u32(0x00010000, 48 + file.length),
    u16(tables.size, 0),
    u32(sfnt(tables, order).length, compressed.length),
    u16(1, 0),
    // No metadata or private data.
    Buffer.alloc(20),
    file,
  ]);
}

export function buildFont() {
  const contours = capsSpace();
  const tables = buildTables(contours);
  return {
    ttf: sfnt(withFontChecksum(tables, TTF_ORDER), TTF_ORDER),
    woff2: woff2(tables, contours),
  };
}

if (import.meta.main) {
  const font = buildFont();
  await Bun.write(`${import.meta.dir}/ChordSymbols.ttf`, font.ttf);
  await Bun.write(`${import.meta.dir}/ChordSymbols.woff2`, font.woff2);
}
