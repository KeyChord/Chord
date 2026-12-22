/**
 * Writes the `.DS_Store` that arranges a disk image's window: its size, its background, and where
 * the icons are. Finder writes this file itself when someone arranges a window by hand, but it
 * can't be scripted on CI.
 *
 * Apple documents none of these formats. This writes them as dmgbuild 1.6.5 does, with the
 * ds_store and mac_alias libraries (MIT, Alastair Houghton), down to the byte: the test compares
 * the result with the file they wrote for a released Chord.
 */

export type DmgLayout = {
  volume: {
    name: string;
    uuid: string;
    size: number;
    created: Date;
  };
  /** The background image, a file at the top of the volume. */
  background: { name: string; id: number; created: Date };
  /** The window's distance from the screen's bottom left corner, and its size. */
  window: { x: number; y: number; width: number; height: number };
  iconSize: number;
  textSize: number;
  /** The middle of each icon, by the name of its file. */
  icons: Record<string, [x: number, y: number]>;
};

/** Every volume's top folder has this ID. */
const ROOT_FOLDER_ID = 2;

const u16 = (...values: number[]) => {
  const bytes = Buffer.alloc(2 * values.length);
  values.forEach((value, at) => bytes.writeUInt16BE(value & 0xffff, 2 * at));
  return bytes;
};
const u32 = (...values: number[]) => {
  const bytes = Buffer.alloc(4 * values.length);
  values.forEach((value, at) => bytes.writeUInt32BE(value >>> 0, 4 * at));
  return bytes;
};
const u32le = (...values: number[]) => u32(...values).swap32();
const utf16 = (text: string) => Buffer.from(text, "utf16le").swap16();
const padded = (bytes: Buffer, multiple: number) =>
  Buffer.concat([bytes, Buffer.alloc((multiple - (bytes.length % multiple)) % multiple)]);

/** A plain number is an integer in a property list, and this is how to ask for a real one. */
class Real {
  constructor(readonly value: number) {}
}
type PlistValue = boolean | number | string | Real | Buffer;

/** A binary property list that holds one dictionary. */
export function binaryPlist(dictionary: Record<string, PlistValue>) {
  const objects: Buffer[] = [];
  const known = new Map<string, number>();
  const add = (value: PlistValue) => {
    const bytes = plistScalar(value);
    // Equal values are stored once.
    const key = bytes.toString("latin1");
    if (!known.has(key)) known.set(key, objects.push(bytes));
    return known.get(key)!;
  };
  const keys = Object.keys(dictionary).sort();
  if (keys.length * 2 > 254) throw new Error("Too many entries for one-byte references");
  const references = [...keys.map(add), ...keys.map((key) => add(dictionary[key]!))];
  // The dictionary itself comes first, as object 0.
  objects.unshift(Buffer.concat([plistMarker(0xd0, keys.length), Buffer.from(references)]));

  const header = Buffer.from("bplist00");
  let end = header.length;
  const offsets = objects.map((object) => {
    const at = end;
    end += object.length;
    return at;
  });
  const wide = end > 0xff;
  return Buffer.concat([
    header,
    ...objects,
    wide ? u16(...offsets) : Buffer.from(offsets),
    Buffer.alloc(6),
    // The sizes of an offset and of a reference, then how many objects, the first one, and the table.
    Buffer.from([wide ? 2 : 1, 1]),
    u32(0, objects.length, 0, 0, 0, end),
  ]);
}

function plistMarker(kind: number, length: number) {
  if (length < 15) return Buffer.from([kind | length]);
  if (length < 0x100) return Buffer.from([kind | 15, 0x10, length]);
  return Buffer.concat([Buffer.from([kind | 15, 0x11]), u16(length)]);
}

function plistScalar(value: PlistValue) {
  if (typeof value === "boolean") return Buffer.from([value ? 0x09 : 0x08]);
  if (typeof value === "number") {
    if (!Number.isInteger(value) || value < 0 || value > 0xff)
      throw new Error(`Unsupported: ${value}`);
    return Buffer.from([0x10, value]);
  }
  if (value instanceof Real) {
    const bytes = Buffer.alloc(9, 0x23);
    bytes.writeDoubleBE(value.value, 1);
    return bytes;
  }
  const bytes = typeof value === "string" ? asciiBytes(value) : value;
  return Buffer.concat([plistMarker(typeof value === "string" ? 0x50 : 0x40, bytes.length), bytes]);
}

/** Names in these files have other forms outside ASCII, which nothing here needs. */
function asciiBytes(text: string) {
  if (!/^[\x20-\x7e]*$/.test(text))
    throw new Error(`Only plain ASCII names are supported: ${text}`);
  return Buffer.from(text, "latin1");
}

/** Seconds since 1904, from which classic Mac formats count. */
const macSeconds = (date: Date) => Math.floor(date.getTime() / 1000) + 2082844800;

/** The Alias Manager's record of the background image, which older versions of Finder read. */
export function aliasRecord({ volume, background }: Pick<DmgLayout, "volume" | "background">) {
  const text = (value: string, size: number) => {
    const bytes = asciiBytes(value);
    if (bytes.length >= size) throw new Error(`Too long for an alias: ${value}`);
    return Buffer.concat([
      Buffer.from([bytes.length]),
      bytes,
      Buffer.alloc(size - 1 - bytes.length),
    ]);
  };
  const tag = (id: number, value: Buffer) =>
    Buffer.concat([u16(id, value.length), padded(value, 2)]);
  const unicode = (value: string) => Buffer.concat([u16(value.length), utf16(value)]);
  /** Seconds with a fraction of 1/65536, in eight bytes. */
  const fine = (date: Date) => {
    const bytes = Buffer.alloc(8);
    bytes.writeBigUInt64BE(BigInt(macSeconds(date)) << 16n);
    return bytes;
  };
  const mount = `/Volumes/${volume.name}`;
  const body = Buffer.concat([
    // Version 2, about a file
    u16(2, 0),
    text(volume.name, 28),
    u32(macSeconds(volume.created)),
    Buffer.from("H+"),
    // A fixed disk
    u16(0),
    u32(ROOT_FOLDER_ID),
    text(background.name, 64),
    u32(background.id, macSeconds(background.created)),
    // No type or creator
    Buffer.alloc(8),
    // Not relative to any folder
    u16(-1, -1),
    Buffer.alloc(16),
    tag(0, asciiBytes(volume.name)),
    tag(16, fine(volume.created)),
    tag(17, fine(background.created)),
    tag(2, asciiBytes(`${volume.name}:${background.name}`)),
    tag(14, unicode(background.name)),
    tag(15, unicode(volume.name)),
    tag(18, asciiBytes(`/${background.name}`)),
    tag(19, asciiBytes(mount)),
    u16(-1, 0),
  ]);
  return Buffer.concat([Buffer.alloc(4), u16(body.length + 6), body]);
}

/** The bookmark of the background image, which has taken the alias's place. */
export function bookmark({ volume, background }: Pick<DmgLayout, "volume" | "background">) {
  const STRING = 0x101;
  const DATA = 0x201;
  const item = (kind: number, bytes: Buffer) =>
    padded(Buffer.concat([u32le(bytes.length, kind), bytes]), 4);
  const string = (value: string) => item(STRING, asciiBytes(value));
  const integer = (value: number) => {
    if (value < 0x7fffffff) return item(0x303, u32le(value));
    const bytes = Buffer.alloc(8);
    bytes.writeBigInt64LE(BigInt(value));
    return item(0x304, bytes);
  };
  const boolean = (value: boolean) => item(value ? 0x501 : 0x500, Buffer.alloc(0));
  const date = (value: Date) => {
    const bytes = Buffer.alloc(8);
    // Seconds since 2001
    bytes.writeDoubleBE(Math.floor(value.getTime() / 1000) - 978307200);
    return item(0x400, bytes);
  };
  /** Which properties are set, then which ones are given at all, in eight bytes each. */
  const properties = (set: [low: number, high: number], given: [low: number, high: number]) =>
    item(DATA, u32le(...set, ...given, 0, 0));
  const mount = `/Volumes/${volume.name}`;

  const entries: [key: number, value: Buffer | ((offset: number) => Buffer)][] = [
    // The path and the IDs along it are lists of one, whose item comes right after.
    [0x1004, (offset) => Buffer.concat([item(0x601, u32le(offset + 12)), string(background.name)])],
    [0x1005, (offset) => Buffer.concat([item(0x601, u32le(offset + 12)), integer(background.id)])],
    [0x1040, date(background.created)],
    // A regular file
    [0x1010, properties([1, 0], [0xf, 0])],
    // Where the containing folder is in the path: before it, at the top of the volume
    [0xc001, integer(-1)],
    [0x2002, string(mount)],
    // Not the startup volume
    [0x2030, boolean(false)],
    [0x2005, item(0x901, asciiBytes(`file://${mount}`))],
    [0x2010, string(volume.name)],
    [0x2012, integer(volume.size)],
    [0x2013, date(volume.created)],
    [0x2011, string(volume.uuid.toUpperCase())],
    // A local, internal volume with lasting file IDs
    [0x2020, properties([0x81, 1], [0x13ef, 1])],
    // Made without a security scope
    [0xd010, integer(512)],
    [0xd001, boolean(true)],
    [0xc011, string("unknown")],
    [0xc012, integer(99)],
  ];
  // Offsets count from the first one, which says where the table is.
  let offset = 4;
  const index: [key: number, offset: number][] = [];
  const data = entries.map(([key, value]) => {
    index.push([key, offset]);
    const bytes = typeof value === "function" ? value(offset) : value;
    offset += bytes.length;
    return bytes;
  });
  index.sort(([a], [b]) => a - b);
  const table = Buffer.concat(index.map(([key, at]) => u32le(key, at, 0)));
  const HEADER = 48;
  const contents = Buffer.concat([
    u32le(offset),
    ...data,
    u32le(table.length - 8, 0xfffffffe, 1, 0, index.length),
    table,
  ]);
  return Buffer.concat([
    Buffer.from("book"),
    u32le(HEADER + contents.length, 0x10040000, HEADER),
    Buffer.alloc(HEADER - 16),
    contents,
  ]);
}

function dsStoreRecords(layout: DmgLayout) {
  const { window, icons, iconSize, textSize } = layout;
  const blob = (bytes: Buffer) => Buffer.concat([Buffer.from("blob"), u32(bytes.length), bytes]);
  const record = (file: string, property: string, value: Buffer) => {
    const name = utf16(asciiBytes(file).toString("latin1"));
    return Buffer.concat([u32(file.length), name, Buffer.from(property), value]);
  };
  const files = Object.entries(icons).sort(([a], [b]) =>
    a.toLowerCase() < b.toLowerCase() ? -1 : 1,
  );
  // In the order Finder searches them: by file, then by property.
  return [
    record(
      ".",
      "bwsp",
      blob(
        binaryPlist({
          ContainerShowSidebar: false,
          PreviewPaneVisibility: false,
          ShowPathbar: false,
          ShowSidebar: false,
          ShowStatusBar: false,
          ShowTabView: false,
          ShowToolbar: false,
          SidebarWidth: 0,
          WindowBounds: `{{${window.x}, ${window.y}}, {${window.width}, ${window.height}}}`,
        }),
      ),
    ),
    record(".", "icvl", Buffer.from("typeicnv")),
    record(
      ".",
      "icvp",
      blob(
        binaryPlist({
          arrangeBy: "none",
          backgroundColorBlue: new Real(1),
          backgroundColorGreen: new Real(1),
          backgroundColorRed: new Real(1),
          backgroundImageAlias: aliasRecord(layout),
          backgroundType: 2,
          gridOffsetX: new Real(0),
          gridOffsetY: new Real(0),
          gridSpacing: new Real(100),
          iconSize: new Real(iconSize),
          labelOnBottom: true,
          scrollPositionX: new Real(0),
          scrollPositionY: new Real(0),
          showIconPreview: false,
          showItemInfo: false,
          textSize: new Real(textSize),
          viewOptionsVersion: 1,
        }),
      ),
    ),
    record(".", "pBBk", blob(bookmark(layout))),
    record(".", "vSrn", Buffer.concat([Buffer.from("long"), u32(1)])),
    ...files.map(([file, [x, y]]) => record(file, "Iloc", blob(u32(x, y, 0xffffffff, 0xffff0000)))),
  ];
}

/**
 * The file is a small heap whose blocks are each a power of two long and start at a multiple of
 * that. A tree in it holds the records, which here all fit on its one page.
 */
export function dsStore(layout: DmgLayout) {
  const PAGE = 4096;
  const records = dsStoreRecords(layout);
  const page = Buffer.concat([u32(0, records.length), ...records]);
  if (page.length > PAGE) throw new Error("The window's records don't fit on one page");

  // Each block's place and the power of two it is long: the index, the tree's header, the page.
  const [index, header, tree] = [
    { at: 2048, power: 11 },
    { at: 32, power: 5 },
    { at: 8192, power: 13 },
  ];
  const blocks = [index, header, tree];
  const used = new Set(blocks.map(({ power }) => power));
  // One free block of every other length, each as far from the start as it is long.
  const free = Array.from({ length: 32 }, (_, power) =>
    power < 5 || power > 30 || used.has(power) ? u32(0) : u32(1, 2 ** power),
  );
  const name = Buffer.from("DSDB");

  const file = Buffer.alloc(4 + tree.at + 2 ** tree.power);
  const write = (at: number, ...parts: Buffer[]) => Buffer.concat(parts).copy(file, at);
  write(
    0,
    u32(1),
    Buffer.from("Bud1"),
    u32(index.at, 2 ** index.power, index.at, 0x100c, 0x87, 0x200b, 0),
  );
  // Places are counted from the fifth byte.
  write(4 + header.at, u32(2, 0, records.length, 1, PAGE));
  write(
    4 + index.at,
    u32(blocks.length, 0, ...blocks.map(({ at, power }) => at | power)),
    Buffer.alloc(4 * (256 - blocks.length)),
    u32(1),
    Buffer.from([name.length]),
    name,
    u32(1),
    ...free,
  );
  write(4 + tree.at, page);
  return file;
}
