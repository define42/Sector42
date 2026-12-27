// Read only ZIP metadata and selected map data. No archive paths reach disk.
const MiB = 1024 * 1024;
const decoder = new TextDecoder();
const wanted = name => /\.(pak|bsp)$/i.test(name) || /^palette\.lmp$/i.test(name);
const u16 = (view, offset) => view.getUint16(offset, true);
const u32 = (view, offset) => view.getUint32(offset, true);
const check = ok => { if (!ok) throw new Error("Damaged or unsupported ZIP archive."); };

async function view(file, start, length) {
  check(start >= 0 && start + length <= file.size);
  return new DataView(await file.slice(start, start + length).arrayBuffer());
}

// PK3s also use ZIP32. Callers can retain selected directory entries and
// extract them later, without reading the full pack into memory.
export async function directory(file, add, include = wanted) {
  // The ZIP32 end record can be followed by up to 65535 bytes of comment.
  const length = Math.min(file.size, 22 + 65535);
  const tail = await view(file, file.size - length, length);
  let e = length - 22;
  while (e >= 0 && (u32(tail, e) !== 0x06054b50 || e + 22 + u16(tail, e + 20) !== length)) e--;
  check(e >= 0 && u32(tail, e + 4) === 0);
  const count = u16(tail, e + 10);
  const bytes = u32(tail, e + 12);
  const start = u32(tail, e + 16);
  check(count < 65535 && count === u16(tail, e + 8) && bytes <= 8 * MiB);
  check(start + bytes === file.size - length + e);
  const dir = await view(file, start, bytes);
  let p = 0;
  for (let i = 0; i < count; i++) {
    check(p + 46 <= bytes && u32(dir, p) === 0x02014b50);
    const n = u16(dir, p + 28);
    const next = p + 46 + n + u16(dir, p + 30) + u16(dir, p + 32);
    check(next <= bytes && u16(dir, p + 34) === 0);
    const original = new Uint8Array(dir.buffer, p + 46, n);
    const path = decoder.decode(original).replaceAll("\\", "/");
    const name = path.split("/").pop();
    if (include(name, path)) {
      check(n <= 4096 && !path.startsWith("/") && !path.split("/").includes("..") && !/[:\x00-\x1f]/.test(path));
      const flags = u16(dir, p + 8);
      const method = u16(dir, p + 10);
      const packed = u32(dir, p + 20);
      const size = u32(dir, p + 24);
      const offset = u32(dir, p + 42);
      // Allow UTF-8, data descriptors and deflate options. No encryption or links.
      check(!(flags & ~0x080e) && (u32(dir, p + 38) >>> 28) !== 10);
      check((method === 0 && packed === size) || method === 8);
      check(packed <= size + MiB && offset + 30 + n + packed <= start);
      add({ file, path, name, size, packed, offset, flags, method, crc: u32(dir, p + 16),
        limit: start, original: original.slice() });
    }
    p = next;
  }
  check(p === bytes);
}

const crcTable = Uint32Array.from({ length: 256 }, (_, value) => {
  for (let i = 0; i < 8; i++) value = (value >>> 1) ^ ((value & 1) ? 0xedb88320 : 0);
  return value;
});

export async function extract({ file, name, size, packed, offset, flags, method, crc, limit, original }) {
  const local = await view(file, offset, 30 + original.length);
  check(u32(local, 0) === 0x04034b50 && u16(local, 6) === flags && u16(local, 8) === method);
  check(u16(local, 26) === original.length && original.every((v, i) => local.getUint8(30 + i) === v));
  if (!(flags & 8)) check(u32(local, 14) === crc && u32(local, 18) === packed && u32(local, 22) === size);
  const start = offset + local.byteLength + u16(local, 28);
  check(start + packed <= limit);
  let stream = file.slice(start, start + packed).stream();
  if (method === 8) stream = stream.pipeThrough(new DecompressionStream("deflate-raw"));
  const reader = stream.getReader();
  const parts = [];
  let total = 0, sum = -1;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.length;
      check(total <= size); // Stop as soon as actual output exceeds its declared budget.
      for (let i = 0; i < value.length; i++) sum = (sum >>> 8) ^ crcTable[(sum ^ value[i]) & 255];
      parts.push(value);
    }
  } finally {
    await reader.cancel();
  }
  check(total === size && (~sum >>> 0) === crc);
  return new File(parts, name);
}

export async function expand(files) {
  const entries = [];
  let total = 0;
  function add(entry) {
    total += entry.size;
    if (entry.size > 192 * MiB || total > 320 * MiB || entries.length >= 256) {
      throw new Error("Select at most 256 map files, 192 MiB each and 320 MiB total.");
    }
    entries.push(entry);
  }
  for (const file of files) {
    if (/\.zip$/i.test(file.name)) await directory(file, add);
    else if (wanted(file.name)) add({ file, size: file.size });
  }
  // Check all declared sizes first, then inflate one entry at a time.
  const result = [];
  for (const entry of entries) result.push(entry.original ? await extract(entry) : entry.file);
  return result;
}
