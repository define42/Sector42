// Look up only curated, same-origin files shipped with this build.
// The list is empty when there is no bundled artwork.
import { indexPk3 } from "./pk3.js";

export async function bundledWeapons() {
  const request = async path => {
    const response = await fetch(new URL("./armory/" + path, import.meta.url), {
      mode:"same-origin", redirect:"error", signal:AbortSignal.timeout(20000)
    });
    if (!response.ok) throw Error("Could not read " + path);
    return response;
  };
  const names = await (await request("index.json")).json();
  if (!Array.isArray(names) || names.length > 64 || new Set(names).size !== names.length ||
      names.some(name => typeof name !== "string" || !/^[a-z0-9][a-z0-9_.-]*\.pk3$/i.test(name))) {
    throw Error("Invalid weapon pack list");
  }
  if (!names.length) return null;
  let remaining = 64 * 1024 * 1024;
  const files = [];
  for (const name of names) {
    const response = await request(name);
    if (Number(response.headers.get("content-length")) > remaining) throw Error("Weapon packs exceed 64 MiB");
    const blob = await response.blob();
    remaining -= blob.size;
    if (remaining < 0) throw Error("Weapon packs exceed 64 MiB");
    files.push(new File([blob],name));
  }
  const pack = await indexPk3(files);
  if (!pack.weapons.length) throw Error("No weapon models in the bundled packs");
  return pack;
}

// A map can bring its own models. Keep bundled ones available and let local
// files override individual IDs without retaining every prior map collection.
export class Armory {
  constructor(engine, onEquip) {
    this.engine = engine;
    this.onEquip = onEquip;
    this.bundled = [];
    this.items = [];
    this.current = "";
    this.version = 0;
  }

  load(pack, bundled = false) {
    const additions = pack.weapons.map(model => ({...model, tiles:pack.tiles}));
    if (bundled) this.bundled = additions;
    // Keep the nine numbered arena slots in gameplay order.
    const byId = new Map(pack.profiles ? [] : this.bundled.map(model => [model.id,model]));
    for (const model of additions) byId.set(model.id,model);
    this.items = [...byId.values()];
    const start = additions.find(m => m.id === "machinegun") || additions[0];
    return this.equip(start?.id ?? "");
  }

  async equip(id) {
    // Do not install an obsolete selection after a slow texture decode.
    const version = ++this.version;
    const engine = this.engine;
    engine.discard_weapon();
    const model = this.items.find(m => m.id === id);
    if (!model) {
      this.current = "";
      engine.clear_weapon();
      this.onEquip(null, null);
      return;
    }
    try {
      const [body, barrel, sound, hand] = await Promise.all([
        model.bytes(), model.barrel().catch(() => new Uint8Array()), model.sound().catch(() => null),
        model.hand().catch(() => new Uint8Array())
      ]);
      if (version !== this.version) return;
      const materials = engine.prepare_weapon(body, barrel, hand, model.id);
      const tiles = await model.tiles(materials,512);
      if (version !== this.version) return;
      engine.install_weapon(tiles);
      this.current = id;
      this.onEquip(model, sound);
    } catch (error) {
      if (version !== this.version) return;
      this.current = "";
      engine.clear_weapon();
      this.onEquip(null, null);
      throw error;
    } finally {
      if (version === this.version) engine.discard_weapon();
    }
  }
}
