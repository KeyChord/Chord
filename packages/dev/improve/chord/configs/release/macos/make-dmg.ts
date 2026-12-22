import { mkdtempSync, rmSync, symlinkSync } from "node:fs";
import { stat, statfs } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { $ } from "bun";
import { dsStore } from "#dmg-layout";

const BACKGROUND = join(import.meta.dir, "@assets/dmg/background.tiff");

/** Room for the background, the icon and the volume's own records, all left out of the result. */
const SPARE_KILOBYTES = 128 * 1024;

/** Signs the disk image with whatever signed the app in it, which may be nothing at all. */
async function signLikeApp(app: string, dmg: string) {
  const { stderr } = await $`codesign -dvv ${app}`.nothrow().quiet();
  const identity = /^Authority=(.+)$/m.exec(stderr.toString())?.[1];
  // Apple won't notarize a signature without a trusted timestamp.
  const timestamp = process.env.CODESIGN_NO_TIMESTAMP ? [] : ["--timestamp"];
  if (identity) await $`codesign --force ${timestamp} --sign ${identity} ${dmg}`.quiet();
}

/** The facts about a new volume that tell Finder which one its background is on. */
async function describeVolume(mount: string, background: string) {
  const info = await $`diskutil info -plist ${mount} | plutil -extract VolumeUUID raw -`.text();
  const [volume, image, space] = await Promise.all([
    stat(mount),
    stat(join(mount, background)),
    statfs(mount),
  ]);
  return {
    volume: { uuid: info.trim(), size: space.blocks * space.bsize, created: volume.birthtime },
    background: { name: background, id: image.ino, created: image.birthtime },
  };
}

/**
 * Makes the disk image people download, which opens to a window with an arrow from Chord to the
 * Applications folder and says what to do. Tauri's bundler only arranges that window when Finder
 * can be scripted, so on CI it leaves a blank window with the folder before the app.
 *
 * The arrangement is written directly, with no Finder involved. That has to be done for each
 * disk image: the reference to the background image names the volume it was made on, so Finder
 * shows no background with a copy of the arrangement from another disk image.
 */
export async function makeDmg(app: string, output: string, icon?: string) {
  const name = basename(app);
  const volume = basename(app, ".app");
  const work = mkdtempSync(join(tmpdir(), "chord-dmg-"));
  const image = join(work, "writable.dmg");
  // A folder of its own, because a volume called Chord may be open already.
  const mount = join(work, "volume");
  try {
    const kilobytes = Number.parseInt(await $`du -sk ${app}`.text(), 10) + SPARE_KILOBYTES;
    await $`hdiutil create -volname ${volume} -fs HFS+ -fsargs ${"-c c=64,a=16,e=16"} -size ${kilobytes}k ${image}`.quiet();
    await $`hdiutil attach -nobrowse -noautoopen -owners off -mountpoint ${mount} ${image}`.quiet();
    try {
      if (icon) {
        await Bun.write(join(mount, ".VolumeIcon.icns"), Bun.file(icon));
        await $`SetFile -a C ${mount}`.quiet();
      }
      const background = ".background.tiff";
      await Bun.write(join(mount, background), Bun.file(BACKGROUND));
      // Keeps the app's signature intact.
      await $`ditto ${app} ${join(mount, name)}`.quiet();
      symlinkSync("/Applications", join(mount, "Applications"));

      const facts = await describeVolume(mount, background);
      const layout = dsStore({
        volume: { name: volume, ...facts.volume },
        background: facts.background,
        window: { x: 200, y: 120, width: 660, height: 400 },
        iconSize: 128,
        textSize: 14,
        icons: { [name]: [170, 170], Applications: [490, 170] },
      });
      await Bun.write(join(mount, ".DS_Store"), layout);
      rmSync(join(mount, ".Trashes"), { recursive: true, force: true });
      await $`sync`.quiet();
    } finally {
      // Everything is written, so it is safe to insist if something such as Spotlight is reading it.
      const { exitCode } = await $`hdiutil detach ${mount}`.nothrow().quiet();
      if (exitCode !== 0) await $`hdiutil detach -force ${mount}`.quiet();
    }
    await $`hdiutil resize -sectors min ${image}`.quiet();
    await $`hdiutil convert ${image} -format UDZO -imagekey zlib-level=9 -ov -o ${output}`.quiet();
    await signLikeApp(app, output);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}
