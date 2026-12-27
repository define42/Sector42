// Run with Node 24. Fixtures contain only synthetic data and use browser APIs
// for the actual reads, so no DOM, external archives or npm packages are needed.
import assert from "node:assert/strict";
import test from "node:test";
import { crc32, deflateRawSync } from "node:zlib";
import { indexPk3 } from "../web/pk3.js";

function pack(filename, files, deflate = false) {
  const local = [], central = [];
  let offset = 0;
  for (const [path, content] of Object.entries(files)) {
    const name = Buffer.from(path), data = Buffer.from(content);
    const bytes = deflate ? deflateRawSync(data) : data;
    const header = Buffer.alloc(30), record = Buffer.alloc(46);
    header.writeUInt32LE(0x04034b50);
    header.writeUInt16LE(20, 4);
    header.writeUInt16LE(deflate ? 8 : 0, 8);
    header.writeUInt32LE(crc32(data), 14);
    header.writeUInt32LE(bytes.length, 18);
    header.writeUInt32LE(data.length, 22);
    header.writeUInt16LE(name.length, 26);
    record.writeUInt32LE(0x02014b50);
    header.copy(record, 6, 4, 30);
    record.writeUInt32LE(offset, 42);
    local.push(header, name, bytes);
    central.push(record, name);
    offset += header.length + name.length + bytes.length;
  }
  const end = Buffer.alloc(22), dir = Buffer.concat(central);
  end.writeUInt32LE(0x06054b50);
  end.writeUInt16LE(central.length / 2, 8);
  end.writeUInt16LE(central.length / 2, 10);
  end.writeUInt32LE(dir.length, 12);
  end.writeUInt32LE(offset, 16);
  return new File([...local, dir, end], filename);
}

test("later PK3s override earlier maps regardless of picker order", async () => {
  const base = pack("a.pk3", {"maps/example.bsp":"old", "maps/unrelated.txt":"ignore"});
  const patch = pack("z.pk3", {"MAPS/Example.BSP":"new"}, true);
  const {levels} = await indexPk3([patch,base]);
  assert.equal(levels.length, 1);
  assert.equal(levels[0].label, "Example · z.pk3");
  assert.equal(new TextDecoder().decode(await levels[0].bytes()), "new");
});

test("shader stages resolve to local TGA tiles and reuse the diffuse image", async () => {
  // 1 × 2 pixels, 24-bit BGR, bottom row first.
  const tga = [0,0,2,0,0,0,0,0,0,0,0,0,1,0,2,0,24,0, 0,0,255, 0,255,0];
  const images = pack("images.pk3", {"textures/redgreen.tga":tga});
  const scripts = pack("materials.pk3", {
    "scripts/demo.shader":"textures/wall { { map $lightmap } { map textures/redgreen.jpg } }"
  });
  const {tiles} = await indexPk3([images,scripts]);
  const pixels = await tiles(["textures/wall","textures/redgreen"]);
  const size = 128 * 128 * 4;
  assert.equal(pixels.length, 2 * size);
  assert.deepEqual([...pixels.slice(0,4)], [0,255,0,255]);
  assert.deepEqual([...pixels.slice(size-4,size)], [255,0,0,255]);
  assert.deepEqual(pixels.slice(0,size), pixels.slice(size));
});

test("rejects path traversal and checks the CRC when reading a map", async () => {
  await assert.rejects(indexPk3([pack("bad.pk3", {"../escape.tga":"x"})]));
  const file = pack("bad.pk3", {"maps/a.bsp":"abc"});
  const data = new Uint8Array(await file.arrayBuffer());
  data[30 + "maps/a.bsp".length] ^= 1;
  const {levels} = await indexPk3([new File([data], file.name)]);
  await assert.rejects(levels[0].bytes());
});

test("broken or missing images produce the same fallback", async () => {
  const bad = await indexPk3([pack("bad.pk3", {"textures/brick.tga":[0]})]);
  const empty = await indexPk3([]);
  const names = ["textures/brick"];
  assert.deepEqual(await bad.tiles(names), await empty.tiles(names));
  await assert.rejects(bad.tiles(Array(257).fill("textures/brick")));
});
