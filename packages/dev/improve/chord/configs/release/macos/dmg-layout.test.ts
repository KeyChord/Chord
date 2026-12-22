import { expect, test } from "bun:test";
import { aliasRecord, binaryPlist, dsStore, type DmgLayout } from "#dmg-layout";

/** The disk image of Chord 0.4.5 for Apple Silicon, whose window dmgbuild 1.6.5 arranged. */
const RELEASED_0_4_5: DmgLayout = {
  volume: {
    name: "Chord",
    uuid: "10FE4E4F-8441-3A67-8829-C09F2C14ABAA",
    size: 279_244_800,
    created: new Date("2026-12-16T16:34:13Z"),
  },
  background: { name: ".background.tiff", id: 19, created: new Date("2026-12-16T16:34:15Z") },
  window: { x: 200, y: 120, width: 660, height: 400 },
  iconSize: 128,
  textSize: 14,
  icons: { "Chord.app": [170, 170], Applications: [490, 170] },
};

test("the window is arranged with the same bytes as a released disk image", () => {
  const file = dsStore(RELEASED_0_4_5);
  expect(file.length).toBe(16_388);
  expect(new Bun.CryptoHasher("sha256").update(file).digest("hex")).toBe(
    "1421744c04c948ecf81c612edcd3a65ecc1810469c3157a9244a9f82d3745a54",
  );
});

test("the order icons are given in makes no difference", () => {
  const icons = { Applications: [490, 170], "Chord.app": [170, 170] } satisfies DmgLayout["icons"];
  expect(dsStore({ ...RELEASED_0_4_5, icons })).toEqual(dsStore(RELEASED_0_4_5));
});

test("a name the formats can't hold as written is refused, not mangled", () => {
  const named = (name: string) => ({
    ...RELEASED_0_4_5,
    volume: { ...RELEASED_0_4_5.volume, name },
  });
  expect(() => dsStore(named("Akkord é"))).toThrow("ASCII");
  expect(() => aliasRecord(named("A volume name of 28 characters"))).toThrow("Too long");
  expect(() => binaryPlist({ size: 256 })).toThrow("Unsupported");
});
