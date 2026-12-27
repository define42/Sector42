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
    fetch("./pkg/oa/maps.json").then(res => res.json()), file("materials"), file("weapons")
  ]).catch(error => { common = null; throw error; }));
  const [names, materials, weapons] = files;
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
  let current;
  const levels = names.map(name => ({
    label:name,
    async bytes() {
      current = await indexPk3([materials,await file(name)]);
      return current.levels[0].bytes();
    }
  }));
  return {levels, arena:pack, tiles:names => current.tiles(names), weapons:[]};
}

export async function loadActor(engine, arena, id) {
  const model = await file("bot-"+id);
  const records = new Map();
  await directory(model,entry => records.set(entry.name,entry),() => true);
  const read = async name => extract(records.get(name));
  const mesh = async part => new Uint8Array(await (await read(part+".md3")).arrayBuffer());
  const skin = async part => (await read(part+"_red.skin")).text();
  const parts = ["lower","upper","head"];
  const gun = arena.weapons.find(w => w.id === "machinegun");
  const textures = await indexPk3([model]);
  const names = engine.prepare_actor(...await Promise.all(parts.map(mesh)),await gun.bytes(),
    (await Promise.all(parts.map(skin))).join("\n"),await (await read("animation.cfg")).text());
  const pixels = await textures.tiles(names,256);
  const metal = await arena.tiles(names,256);
  names.forEach((name,i) => {
    const bytes=256*256*4;
    if (!name.startsWith("models/players/")) pixels.set(metal.subarray(i*bytes,(i+1)*bytes),i*bytes);
  });
  engine.install_actor(pixels);
}
