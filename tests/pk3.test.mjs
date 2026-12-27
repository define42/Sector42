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

test("AAS overrides follow map names and missing routes stay optional", async () => {
  const maps = pack("a.pk3", {"maps/example.bsp":"map", "maps/free.bsp":"map", "maps/example.aas":"old"});
  const patch = pack("z.pk3", {"MAPS/Example.AAS":"patched"},true);
  const {levels} = await indexPk3([patch,maps]);
  assert.equal(new TextDecoder().decode(await levels[0].navigation()), "patched");
  assert.equal((await levels[1].navigation()).length,0);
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

// Silent 8 kHz, 8-bit, mono PCM.
function wav(samples = 32) {
  const data = Buffer.alloc(44 + samples);
  data.write("RIFF");
  data.writeUInt32LE(36 + samples, 4);
  data.write("WAVEfmt ", 8);
  data.writeUInt32LE(16, 16);
  data.writeUInt16LE(1, 20);
  data.writeUInt16LE(1, 22);
  data.writeUInt32LE(8000, 24);
  data.writeUInt32LE(8000, 28);
  data.writeUInt16LE(1, 32);
  data.writeUInt16LE(8, 34);
  data.write("data", 36);
  data.writeUInt32LE(samples, 40);
  data.fill(128, 44);
  return data;
}

test("weapon parts and materials resolve across patches without a map", async () => {
  const base = pack("a.pk3", {
    "models/weapons2/machinegun/machinegun.md3": "body",
    "models/weapons2/machinegun/machinegun_barrel.md3": "barrel",
    "sound/weapons/machinegun/machgf1b.wav": wav(),
    "models/weapons/test_beam/test_beam.md3": "my gun",
    "models/weapons2/notagun/notagun_flash.md3": "ignore",
    "models/weapons/orphan/orphan_barrel.md3": "ignore",
    "models/weapons2/skip/different.md3": "ignore",
    "models/weapons/test_beam/paint.tga": [0,0,2,0,0,0,0,0,0,0,0,0,1,0,1,0,24,0,42,45,48]
  });
  const patch = pack("z.pk3", {
    "MODELS/WEAPONS2/MachineGun/MachineGun.md3": "patched",
    "MODELS/WEAPONS2/MachineGun/MachineGun_hand.md3": "socket",
    "scripts/weapon.shader": "models/weapons/test_beam/body { { map models/weapons/test_beam/paint.tga } }"
  }, true);
  const {levels, weapons, tiles} = await indexPk3([patch,base]);
  assert.equal(levels.length, 0);
  assert.deepEqual(weapons.map(w => w.id), ["machinegun", "test_beam"]);
  const [gun, beam] = weapons;
  assert.equal(gun.label, "Machine gun");
  assert.equal(beam.label, "Test beam");
  assert.equal(new TextDecoder().decode(await gun.bytes()), "patched");
  assert.equal(new TextDecoder().decode(await gun.barrel()), "barrel");
  assert.equal(new TextDecoder().decode(await gun.hand()), "socket");
  assert.deepEqual(await beam.hand(),new Uint8Array());
  assert.deepEqual(await gun.sound(), new Uint8Array(wav()));
  assert.deepEqual(await beam.barrel(), new Uint8Array());
  assert.deepEqual(await beam.sound(), new Uint8Array());
  const pixels = await tiles(["MODELS\\weapons\\test_beam\\body.TGA"]);
  assert.deepEqual([...pixels.slice(0,4)], [48,45,42,255]);
});

test("weapon sound selection is restricted to short firing WAVs", async () => {
  const {weapons} = await indexPk3([pack("effects.pk3", {
    "models/weapons2/a/a.md3":"a",
    "sound/weapons/a/fire.wav": wav(),
    "models/weapons2/b/b.md3":"b",
    "sound/weapons/b/fire.wav": wav(40000),
    "models/weapons2/c/c.md3":"c",
    "sound/weapons/c/c_fire.wav": "invalid",
    "models/weapons2/d/d.md3":"d",
    "sound/weapons/d/hit.wav": wav(),
    "sound/music/d/fire.wav": wav(),
    "models/weapons2/e/e.md3":"e",
    "sound/weapons/e/fire.wav": Buffer.alloc(1024 * 1024 + 1)
  }, true)]);
  assert.deepEqual(await weapons[0].sound(), new Uint8Array(wav()));
  for (const weapon of weapons.slice(1)) assert.deepEqual(await weapon.sound(), new Uint8Array());
});

test("oversized models fail on demand even when compressed", async () => {
  const {weapons} = await indexPk3([pack("big.pk3", {
    "models/weapons/z/z.md3":Buffer.alloc(8 * 1024 * 1024 + 1)
  }, true)]);
  await assert.rejects(weapons[0].bytes(), /8 MiB/);
});
