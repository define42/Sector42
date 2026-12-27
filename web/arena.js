import { setItemSound } from "./hunt.js";
import { indexPk3 } from "./pk3.js";
import { directory, extract } from "./archive.js";

async function file(name) {
  if (!/^[a-z0-9_-]+$/.test(name)) throw Error("Invalid arena name");
  const res = await fetch("./pkg/oa/"+name+".pk3");
  if (!res.ok) throw Error("Missing arena data for "+name);
  return new File([await res.blob()], name+".pk3");
}

// Cache the shared materials and armory, but only one arena's textures.
let common;
export async function arenaCollection() {
  const files = await (common ??= Promise.all([
    fetch("./pkg/oa/maps.json").then(res => res.json()), file("materials"), file("weapons"),
    file("items"), fetch("./pkg/oa/bots.json").then(res => res.json())
  ]).catch(error => { common = null; throw error; }));
  const [names, materials, weapons, items, profiles] = files;
  const pack = await indexPk3([weapons]);
  const ids = ["gauntlet","machinegun","shotgun","grenadel","rocketl","lightning","railgun","plasma","bfg"];
  pack.weapons = ids.map(id => pack.weapons.find(w => w.id === id)).filter(Boolean);
  const icons = await pack.tiles(ids.map(id => "icons/iconw_"+({rocketl:"rocket",grenadel:"grenade"}[id] || id)));
  pack.weapons.forEach(w => {
    const start=ids.indexOf(w.id)*65536;
    const icon=document.createElement("canvas");
    icon.width=icon.height=128;
    icon.getContext("2d").putImageData(new ImageData(new Uint8ClampedArray(icons.buffer,start,65536),128,128),0,0);
    w.icon=icon;
  });
  const records = new Map();
  await directory(items,entry => records.set(entry.path,entry),() => true);
  pack.items = await indexPk3([materials,items]);
  pack.profiles = profiles;
  pack.mesh = id => bytes(records.get("models/powerups/"+id+".md3"));
  for (const [path,entry] of records) {
    if (path.endsWith(".wav")) setItemSound(path.slice(6,-4),await bytes(entry));
  }
  let current;
  const levels = names.map(name => ({
    label:name,
    navigation: () => current.levels[0].navigation(),
    async bytes() {
      current = await indexPk3([materials,await file(name)]);
      return current.levels[0].bytes();
    }
  }));
  return {levels, arena:pack, tiles:names => current.tiles(names), weapons:[]};
}

async function bytes(entry) {
  return new Uint8Array(await (await extract(entry)).arrayBuffer());
}

export function applyProfile(engine,arena,id,skill) {
  // Profiles in the packs define skills 1, 4 and 5. Interpolate the two
  // middle settings in the same units as the source characteristics.
  const table = arena.profiles[id];
  const row = table[skill] || table[1].map((x,i) => x + (table[4][i]-x)*(skill-1)/3);
  engine.set_profile(new Float32Array(row));
}

export async function loadPickups(engine, arena) {
  for (const id of engine.pickup_models()) {
    const gun = arena.weapons.find(w => w.id === id);
    const mesh = gun ? await gun.bytes() : await arena.mesh(id);
    const names = engine.prepare_pickup(id,mesh,gun ? await gun.barrel() : new Uint8Array());
    const pixels = await (gun ? arena : arena.items).tiles(names,256);
    engine.install_pickup(pixels);
  }
}

let actorVersion=0;
const actors=new Map();
export function cancelActor() { actorVersion++; }

export async function loadActor(engine, arena, id, slot=2) {
  const request = ++actorVersion;
  if (!actors.has(id)) {
    actors.set(id,file("bot-"+id).catch(error=>{actors.delete(id); throw error;}));
  }
  const model = await actors.get(id);
  const records = new Map();
  await directory(model,entry => records.set(entry.name,entry),() => true);
  const read = async name => extract(records.get(name));
  const mesh = async part => new Uint8Array(await (await read(part+".md3")).arrayBuffer());
  const skin = async part => (await read(part+"_red.skin")).text();
  const parts = ["lower","upper","head"];
  const gun = arena.weapons[slot-1];
  const textures = await indexPk3([model]);
  const pieces = await Promise.all(parts.map(mesh));
  const [weapon,barrel] = await Promise.all([gun.bytes(),gun.barrel()]);
  const skins = (await Promise.all(parts.map(skin))).join("\n");
  const animations = await (await read("animation.cfg")).text();
  if (request !== actorVersion) return;
  const names = engine.prepare_actor(...pieces,weapon,barrel,skins,animations);
  const pixels = await textures.tiles(names,256);
  const metal = await arena.tiles(names,256);
  names.forEach((name,i) => {
    const bytes=256*256*4;
    if (!name.startsWith("models/players/")) pixels.set(metal.subarray(i*bytes,(i+1)*bytes),i*bytes);
  });
  if (request === actorVersion) engine.install_actor(pixels);
}
