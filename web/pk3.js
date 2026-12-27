// Treat local PK3s as one virtual directory. The only material instructions
// we interpret are image references. All lookups stay inside selected packs.
import { directory, extract } from "./archive.js";

const MiB = 1024 * 1024;
const tileSize = 128 * 128 * 4;
const mapPath = /^maps\/[^/]+\.bsp$/i;
const materials = /^scripts\/[^/]+\.shader$/i;
const imageType = /\.(tga|jpe?g|png)$/i;
const unpack = async entry => new Uint8Array(await (await extract(entry)).arrayBuffer());

export async function indexPk3(files) {
  if (files.length > 64) throw Error("Select up to 64 PK3 files.");
  const entries = new Map();
  let total = 0, pathBytes = 0;
  // Later patches replace earlier files, independent of file picker order.
  for (const file of [...files].sort((a,b) => a.name.localeCompare(b.name, "en"))) {
    await directory(file, entry => {
      pathBytes += entry.original.length;
      if (++total > 65536 || pathBytes > 8 * MiB) throw Error("PK3 directory too large.");
      entries.set(entry.path.toLowerCase(), entry);
    }, (_, path) => mapPath.test(path) || materials.test(path) || imageType.test(path));
  }
  const levels = [];
  for (const [path, entry] of entries) {
    if (!mapPath.test(path)) continue;
    if (levels.length >= 512) throw Error("Select up to 512 PK3 maps.");
    levels.push({
      label: entry.name.slice(0, -4) + " · " + entry.file.name,
      async bytes() {
        if (entry.size > 192 * MiB) throw Error("BSP exceeds 192 MiB.");
        return unpack(entry);
      }
    });
  }
  let shaders;
  async function tiles(names) {
    if (names.length > 256) throw Error("Too many map textures.");
    shaders ??= await readMaterials(entries);
    const atlas = new Uint8Array(names.length * tileSize);
    const seen = new Map();
    const budget = { bytes: 256 * MiB, pixels: 256 * MiB };
    for (const [i, name] of names.entries()) {
      const offset = i * tileSize;
      const tile = atlas.subarray(offset, offset + tileSize);
      const entry = shaders.get(name.replace(imageType, "")) || image(entries, name);
      if (entry && seen.has(entry)) {
        const previous = seen.get(entry);
        atlas.copyWithin(offset, previous, previous + tileSize);
        continue;
      }
      if (entry && entry.size <= 32 * MiB && entry.size <= budget.bytes) {
        seen.set(entry, offset);
        budget.bytes -= entry.size;
        try {
          const data = await unpack(entry);
          if (/\.tga$/i.test(entry.name)) decodeTga(data, tile, budget);
          else await decodeImage(data, tile, budget);
          continue;
        } catch {
          // A single unreadable image shouldn't make a whole map unplayable.
        }
      }
      missing(name, tile);
    }
    return atlas;
  }
  return { levels, tiles };
}

function image(entries, path) {
  if (!path || path.startsWith("$")) return;
  const key = path.toLowerCase().replaceAll("\\", "/");
  if (imageType.test(key) && entries.has(key)) return entries.get(key);
  const base = key.replace(imageType, "");
  for (const ext of [".tga", ".jpg", ".png", ".jpeg"]) {
    if (entries.has(base + ext)) return entries.get(base + ext);
  }
}

// Quake III shaders may reference a lightmap first or use several additive
// passes. Prefer a diffuse stage, then other visible passes or the editor image.
async function readMaterials(entries) {
  const result = new Map();
  let budget = 8 * MiB, remaining = 512;
  for (const [path, entry] of entries) {
    if (!materials.test(path) || entry.size > MiB || entry.size > budget || remaining <= 0) continue;
    remaining--;
    budget -= entry.size;
    let text;
    try { text = await (await extract(entry)).text(); }
    catch { continue; }
    const clean = text.replace(/\/\*[\s\S]*?(?:\*\/|$)|\/\/[^\n]*/g, " ").toLowerCase();
    let depth = 0, name, previous, diffuse, effect, editor, stage, overlay;
    const tokens = clean.matchAll(/"([^"\n]*)"|[{}]|[^\s{}"]+/g);
    const next = () => {
      const token = tokens.next().value;
      return token?.[1] ?? token?.[0];
    };
    for (let word; (word = next()) !== undefined; previous = word) {
      if (word === "{") {
        if (++depth === 1) {
          name = previous;
          diffuse = effect = editor = undefined;
        }
        if (depth === 2) { stage = undefined; overlay = false; }
      } else if (word === "}" && depth > 0) {
        if (depth === 2) {
          if (overlay) effect ||= stage;
          else diffuse ||= stage;
        }
        if (--depth === 0 && name && (diffuse || effect || editor)) {
          result.set(name.replaceAll("\\", "/").replace(imageType, ""), diffuse || effect || editor);
          if (result.size > 32768) return result;
        }
      } else if (depth === 1 && word === "qer_editorimage") {
        editor = image(entries, next());
      } else if (depth === 2) {
        if (word === "animmap") next(); // frames per second
        if (word === "map" || word === "clampmap" || word === "animmap") stage = image(entries, next());
        if (word === "tcgen" && next() === "environment") overlay = true;
        if (word === "blendfunc" && ["add", "gl_one", "gl_src_alpha"].includes(next())) overlay = true;
      }
    }
  }
  return result;
}

function check(ok) {
  if (!ok) throw Error("Unsupported or damaged texture.");
}

function dimensions(w, h, budget) {
  check(w > 0 && h > 0 && w <= 4096 && h <= 4096 && w * h <= budget.pixels);
  budget.pixels -= w * h;
}

// Check source dimensions before asking the browser to allocate decoded pixels.
async function decodeImage(data, tile, budget) {
  const view = new DataView(data.buffer);
  if (view.getUint32(0) === 0x89504e47) {
    check(view.getUint32(4) === 0x0d0a1a0a && view.getUint32(12) === 0x49484452);
    dimensions(view.getUint32(16), view.getUint32(20), budget);
  } else {
    check(view.getUint16(0) === 0xffd8);
    let p = 2;
    for (;;) {
      check(data[p++] === 255);
      while (data[p] === 255) p++;
      const marker = data[p++], size = view.getUint16(p);
      check(size >= 2 && p + size <= data.length);
      if ([0xc0, 0xc1, 0xc2].includes(marker)) {
        dimensions(view.getUint16(p+5), view.getUint16(p+3), budget);
        break;
      }
      p += size;
    }
  }
  const bitmap = await createImageBitmap(new Blob([data]), {resizeWidth:128, resizeHeight:128});
  try {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 128;
    const ctx = canvas.getContext("2d");
    ctx.drawImage(bitmap, 0, 0, 128, 128);
    tile.set(ctx.getImageData(0, 0, 128, 128).data);
  } finally { bitmap.close(); }
}

function decodeTga(data, tile, budget) {
  const view = new DataView(data.buffer);
  const w = view.getUint16(12, true), h = view.getUint16(14, true);
  dimensions(w, h, budget);
  const type = data[2] & ~8, stride = data[16] / 8, flags = data[17];
  const indexed = type === 1, grayscale = type === 3;
  const colors = view.getUint16(5, true), first = view.getUint16(3, true);
  const channels = indexed ? data[7] / 8 : stride;
  check((flags & 192) === 0 && data[1] === Number(indexed));
  check((indexed || grayscale) ? stride === 1 : type === 2);
  check(grayscale || channels === 3 || channels === 4);
  const palette = 18 + data[0];
  let p = palette + (indexed ? colors * channels : 0);
  let pixels = data.subarray(p);
  if (data[2] & 8) {
    pixels = new Uint8Array(w * h * stride);
    let out = 0;
    while (out < pixels.length) {
      const packet = data[p++];
      const count = (packet & 127) + 1;
      const size = packet & 128 ? stride : count * stride;
      check(p + size <= data.length && out + count * stride <= pixels.length);
      if (packet & 128) {
        for (let i = 0; i < count * stride; i++) pixels[out+i] = data[p + i % stride];
      } else pixels.set(data.subarray(p, p + size), out);
      p += size;
      out += count * stride;
    }
  }
  check(pixels.length >= w * h * stride);
  const source = indexed ? data : pixels;
  for (let y = 0; y < 128; y++) {
    const sy = Math.floor(((flags & 32 ? y : 127-y) + 0.5) * h / 128);
    for (let x = 0; x < 128; x++) {
      const sx = Math.floor(((flags & 16 ? 127-x : x) + 0.5) * w / 128);
      let src = (sy*w + sx) * stride;
      if (indexed) {
        const index = pixels[src] - first;
        check(index >= 0 && index < colors);
        src = palette + index * channels;
      }
      const dst = (y*128 + x) * 4;
      tile[dst] = source[src + (grayscale ? 0 : 2)];
      tile[dst+1] = source[src + (grayscale ? 0 : 1)];
      tile[dst+2] = source[src];
      tile[dst+3] = channels === 4 ? source[src+3] : 255;
    }
  }
}

function missing(name, tile) {
  let hash = 0;
  for (const c of name) hash = Math.imul(hash, 31) + c.charCodeAt(0);
  for (let y = 0; y < 128; y++) {
    for (let x = 0; x < 128; x++) {
      const p = (y*128+x)*4;
      const base = x < 2 || y < 2 ? 65 : 116 + ((x ^ y) & 7);
      tile[p] = base + (hash & 31);
      tile[p+1] = base + ((hash >> 5) & 31);
      tile[p+2] = base + ((hash >> 10) & 31);
      tile[p+3] = 255;
    }
  }
}
