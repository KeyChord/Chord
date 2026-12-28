import { afterAll, expect, test } from "bun:test";
import { mkdtempSync, realpathSync, rmSync } from "node:fs";
import { createServer, type AddressInfo, type Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";

const source = await Bun.file(join(import.meta.dir, "portable-runtime.js")).text();
const root = realpathSync(mkdtempSync(join(tmpdir(), "chord-portable-")));
await Bun.write(join(root, "package.json"), "{}");
afterAll(() => rmSync(root, { recursive: true }));

const command = (...args: string[]) => [process.execPath, "--no-install", "--eval", source, ...args];

test("a vendored module finds its package's files where vendoring puts them", async () => {
  const module = join(root, "js/@scope/name/js/paths.js");
  await Bun.write(
    module,
    `import { resolvePackageFile } from "chord";
    export function main(...paths) {
      console.log(JSON.stringify(paths.map((path) => resolvePackageFile(import.meta, path))));
    }`,
  );
  const paths = ["chords/a.toml", "js/b.js", "target/c.node"];
  const { stdout } = Bun.spawnSync(command("export", module, "main", ...paths));
  expect(JSON.parse(stdout.toString())).toEqual([
    join(root, "chords/@scope/name/chords/a.toml"),
    join(root, "js/@scope/name/js/b.js"),
    join(root, "target/@scope/name/target/c.node"),
  ]);
});

async function* frames(socket: Socket) {
  let pending = Buffer.alloc(0);
  for await (const chunk of socket) {
    pending = Buffer.concat([pending, chunk]);
    while (pending.length >= 4 && pending.length >= 4 + pending.readUInt32BE(0)) {
      const end = 4 + pending.readUInt32BE(0);
      yield JSON.parse(pending.toString("utf8", 4, end));
      pending = pending.subarray(end);
    }
  }
}

function send(socket: Socket, value: unknown) {
  const body = Buffer.from(JSON.stringify(value));
  const header = Buffer.alloc(4);
  header.writeUInt32BE(body.length);
  socket.write(Buffer.concat([header, body]));
}

test("fields that a TOML payload leaves out are null", async () => {
  const module = join(root, "js/context.js");
  await Bun.write(
    module,
    `export default () => function () {
      if (this.focusedWindowId !== null) throw new Error("focusedWindowId: " + this.focusedWindowId);
    };`,
  );
  const connected = Promise.withResolvers<{ socket: Socket; messages: AsyncGenerator<any> }>();
  const server = createServer(async (socket) => {
    const messages = frames(socket);
    const hello = await messages.next();
    if (hello.value.channel === "control") connected.resolve({ socket, messages });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address() as AddressInfo;
  const child = Bun.spawn(command("worker", `127.0.0.1:${port}`, "token"));
  const { socket, messages } = await connected.promise;
  const request = async (value: unknown) => {
    send(socket, value);
    return (await messages.next()).value.result;
  };

  send(socket, { root, cwd: root });
  const { Ok: id } = await request({
    Register: { module, raw: {}, pathslug: "chords/a.toml", app_id: null, args: { Json: [] } },
  });
  const action = { Toml: `[value]\nhandlerId = "${id}"\neventArgs = []\ninput = "a"\n` };
  expect(await request({ Invoke: { action, app_id: null, count: 1 } })).toEqual({ Ok: null });

  socket.end();
  await child.exited;
  server.close();
});
