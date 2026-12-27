import { Engine } from "./pkg/sector42_client.js";
import { expand } from "./archive.js";
import { indexPk3 } from "./pk3.js";

const $ = id => document.getElementById(id);
const bytes = async file => new Uint8Array(await file.arrayBuffer());

// Keep File handles, never duplicate a collection of PAKs in WASM memory.
export async function inspect(files) {
  const pk3 = await indexPk3(files.filter(f => /\.pk3$/i.test(f.name)));
  const levels = pk3.levels;
  let palette = new Uint8Array();
  let issue = "Select a PK3, PAK, BSP or ZIP containing a playable map.";
  for (const file of await expand(files)) {
    const data = await bytes(file);
    if (/^palette\.lmp$/i.test(file.name)) {
      if (data.length === 768) palette = data;
      continue;
    }
    const pak = /\.pak$/i.test(file.name);
    if (!pak && String.fromCharCode(...data.subarray(0,4)) === "IBSP") {
      levels.push({label:file.name,bytes:() => bytes(file)});
      continue;
    }
    if (pak && !palette.length) palette = Engine.palette(data);
    let ids;
    try {
      ids = Engine.maps(data);
    } catch (error) {
      issue = String(error);
      continue;
    }
    for (const id of ids) {
      levels.push({file,id,label:pak ? id+" · "+file.name : file.name});
    }
  }
  if (!levels.length && !pk3.weapons.length) throw Error(issue);
  const first = level => Number(level.id === "start" || /^oa_minia\b/i.test(level.label));
  levels.sort((a,b) => first(b)-first(a) || a.label.localeCompare(b.label, "en", {numeric:true}));
  return {levels, tiles:pk3.tiles, weapons:pk3.weapons, palette:palette.length ? palette : stationPalette()};
}

export async function openLevel(engine, collection, index) {
  const level = collection.levels[index];
  let name;
  if (level.bytes) {
    const names = engine.prepare_ibsp(await level.bytes());
    try {
      name = engine.install_ibsp(await collection.tiles(names));
    } finally {
      engine.discard_ibsp();
    }
    if (name === "IBSP46") name = level.label.split(" · ")[0];
  } else {
    name = engine.load(await bytes(level.file), level.id, collection.palette);
    if (name === "BSP29" || name === "BSP2") name = level.file.name;
  }
  $("level").replaceChildren(...collection.levels.map(({label},i) => new Option(label,i)));
  $("level").value = index;
  $("levels").hidden = false;
  return name.slice(0,48);
}

// A standalone BSP stores palette indices only. Use original color ramps
// so it remains legible even when the user has no companion palette.
function stationPalette() {
  const tones = [
    [233,235,246],[186,135,90],[127,159,166],[154,158,103],
    [185,65,41],[229,145,74],[191,121,88],[220,161,124],
    [190,163,227],[222,132,180],[204,181,163],[198,84,48],
    [247,201,88],[75,166,224],[255,120,40],[117,233,255]
  ];
  return Uint8Array.from({length:768}, (_,i) => {
    const ramp = Math.floor(i/48), step = Math.floor(i/3)%16;
    const value = ramp >= 8 && ramp < 14 ? 15-step : step;
    return 7 + Math.round(tones[ramp][i%3]*(0.045+value/16));
  });
}
