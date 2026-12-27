//! Static world geometry from Quake BSP29 files and PACK archives.
//! All offsets and indices are checked before use. Limits also bound expansion
//! when many faces or texture entries alias the same input bytes.

mod entities;
mod texture;

#[derive(Debug)]
pub struct Level {
    pub name: String,
    /// Unindexed triangles, counterclockwise when viewed from the front.
    pub vertices: Vec<Vertex>,
    pub textures: Vec<Texture>,
    /// Player origin in Quake units, +Z up. Eye height is additional.
    pub spawn: [f32; 3],
    /// Degrees counterclockwise from +X toward +Y.
    pub yaw: f32,
}

#[derive(Debug, Copy, Clone)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// Repeat coordinates, with the texture origin at the top left.
    pub uv: [f32; 2],
    pub texture: usize,
}

#[derive(Debug)]
pub struct Texture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Import a standalone BSP or the entry map of a PAK. Without an embedded
/// gfx/palette.lmp in the archive, palette indices are shown as grayscale.
pub fn load(bytes: &[u8]) -> Result<Level, String> {
    let mut budget = ENTITY_BUDGET;
    let (map, palette) = if bytes.starts_with(b"PACK") {
        unpack(bytes, &mut budget)?
    } else {
        (read_map(bytes, "BSP29", &mut budget)?, None)
    };
    let textures = texture::decode(map.lumps[2], palette)?;
    let vertices = geometry(&map.lumps, &textures)?;
    Ok(Level {
        name: map.name,
        vertices,
        textures,
        spawn: map.spawn,
        yaw: map.yaw,
    })
}

struct Map<'a> {
    lumps: [&'a [u8]; 15],
    name: String,
    spawn: [f32; 3],
    yaw: f32,
}

// An archive can point many entries at the same BSP. Bound the total entity
// data examined when searching for a map with a player start.
const ENTITY_BUDGET: usize = 16 * 1024 * 1024;

fn read_map<'a>(bsp: &'a [u8], fallback_name: &str, budget: &mut usize) -> Result<Map<'a>, String> {
    let header = range(bsp, 0, 4 + 15 * 8)?;
    if int(header, 0) != 29 {
        return Err("Expected a Quake BSP version 29 or PACK archive".into());
    }
    let mut lumps = [&[][..]; 15];
    for (i, lump) in lumps.iter_mut().enumerate() {
        *lump = section(bsp, header, 4 + 8 * i)?;
    }
    *budget = budget
        .checked_sub(lumps[0].len())
        .ok_or("Too much entity data")?;
    let (name, spawn, yaw) = entities::read(lumps[0], fallback_name.to_string())?;
    Ok(Map {
        lumps,
        name,
        spawn,
        yaw,
    })
}

fn unpack<'a>(pak: &'a [u8], budget: &mut usize) -> Result<(Map<'a>, Option<&'a [u8]>), String> {
    let dir = section(pak, range(pak, 0, 12)?, 4)?;
    let entries = records::<64>(dir)?;
    if entries.len() > 65_536 {
        return Err("Too many files in PAK".into());
    }
    let mut map = None;
    let mut palette = None;
    for entry in entries {
        let path = name(&entry[..56]).to_ascii_lowercase();
        if path == "gfx/palette.lmp" {
            palette = Some(range(section(pak, entry, 56)?, 0, 768)?);
        } else if let Some(id) = path
            .strip_prefix("maps/")
            .and_then(|s| s.strip_suffix(".bsp"))
        {
            // Non-playable BSPs (pickup models and scenery) also live in maps/.
            // Keep the first map with a spawn unless we find maps/start.bsp.
            if id == "start" || map.is_none() {
                let bytes = section(pak, entry, 56)?;
                if let Ok(candidate) = read_map(bytes, id, budget) {
                    map = Some(candidate);
                }
            }
        }
    }
    Ok((map.ok_or("PAK has no playable maps/*.bsp entry")?, palette))
}

fn range(bytes: &[u8], offset: usize, len: usize) -> Result<&[u8], String> {
    bytes
        .get(offset..)
        .and_then(|tail| tail.get(..len))
        .ok_or_else(|| "Truncated file or invalid data offset".to_string())
}

fn section<'a>(bytes: &'a [u8], header: &[u8], at: usize) -> Result<&'a [u8], String> {
    range(
        bytes,
        int(header, at) as usize,
        int(header, at + 4) as usize,
    )
}

fn records<const SIZE: usize>(data: &[u8]) -> Result<&[[u8; SIZE]], String> {
    let (records, tail) = data.as_chunks::<SIZE>();
    if !tail.is_empty() {
        return Err(format!("Incomplete {SIZE}-byte record"));
    }
    Ok(records)
}

// These fixed offsets are used only inside prevalidated headers and records.
fn int(b: &[u8], i: usize) -> i32 {
    i32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

fn short(b: &[u8], i: usize) -> usize {
    u16::from_le_bytes([b[i], b[i + 1]]) as usize
}

fn scalar(b: &[u8], i: usize) -> f32 {
    f32::from_bits(int(b, i) as u32)
}

fn point(b: &[u8], offset: usize) -> [f32; 3] {
    [
        scalar(b, offset),
        scalar(b, offset + 4),
        scalar(b, offset + 8),
    ]
}

fn name(b: &[u8]) -> String {
    let end = b.iter().position(|&x| x == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end]).into_owned()
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn geometry(lumps: &[&[u8]; 15], textures: &[Texture]) -> Result<Vec<Vertex>, String> {
    let planes = records::<20>(lumps[1])?;
    let points = records::<12>(lumps[3])?;
    let info = records::<40>(lumps[6])?;
    let faces = records::<20>(lumps[7])?;
    let edges = records::<4>(lumps[12])?;
    let surfedges = records::<4>(lumps[13])?;
    let world = records::<64>(lumps[14])?
        .first()
        .ok_or("Missing world model")?;
    let world_faces = faces
        .get(int(world, 56) as usize..)
        .and_then(|f| f.get(..int(world, 60) as usize))
        .ok_or("Invalid world face range")?;

    let mut vertices = Vec::new();
    let mut budget = 1_000_000_usize;
    for face in world_faces {
        let plane = planes.get(short(face, 0)).ok_or("Invalid plane index")?;
        let sign = if short(face, 2) == 0 { 1.0 } else { -1.0 };
        let normal = point(plane, 0).map(|n| n * sign);
        if !(0.99..=1.01).contains(&dot(normal, normal)) {
            return Err("Invalid face normal".into());
        }
        let tex = info.get(short(face, 10)).ok_or("Invalid texinfo index")?;
        let texture = int(tex, 32) as usize;
        let material = textures.get(texture).ok_or("Invalid texture index")?;

        let count = short(face, 8);
        if count < 3 {
            return Err("Face with fewer than three edges".into());
        }
        budget = budget.checked_sub(count).ok_or("Map geometry too large")?;
        let boundary = surfedges
            .get(int(face, 4) as usize..)
            .and_then(|s| s.get(..count))
            .ok_or("Invalid face edge range")?;
        let vertex = |s: &[u8; 4]| -> Result<Vertex, String> {
            // Negative surfedges traverse the shared edge in reverse.
            let index = int(s, 0);
            let edge = edges
                .get(index.unsigned_abs() as usize)
                .ok_or("Invalid edge index")?;
            let start = short(edge, if index < 0 { 2 } else { 0 });
            let position = point(points.get(start).ok_or("Invalid vertex index")?, 0);
            let uv = [
                (dot(position, point(tex, 0)) + scalar(tex, 12)) / material.width as f32,
                (dot(position, point(tex, 16)) + scalar(tex, 28)) / material.height as f32,
            ];
            if position
                .iter()
                .chain(&uv)
                .any(|x| !x.is_finite() || x.abs() > 1e7)
            {
                return Err("Invalid position or texture coordinate".into());
            }
            Ok(Vertex {
                position,
                normal,
                uv,
                texture,
            })
        };

        // BSP faces are convex. Build a triangle fan and orient it toward
        // the plane normal so the importer is independent of renderer culling.
        let a = vertex(&boundary[0])?;
        let mut b = vertex(&boundary[1])?;
        for s in &boundary[2..] {
            let c = vertex(s)?;
            let delta = |v: Vertex| {
                let [x, y, z] = v.position;
                [x - a.position[0], y - a.position[1], z - a.position[2]]
            };
            let [u, v, w] = delta(b);
            let [x, y, z] = delta(c);
            let orientation = dot([v * z - w * y, w * x - u * z, u * y - v * x], normal);
            if orientation > 0.0 {
                vertices.extend([a, b, c]);
            } else if orientation < 0.0 {
                vertices.extend([a, c, b]);
            }
            b = c;
        }
    }
    if vertices.is_empty() {
        return Err("Map contains no world triangles".into());
    }
    Ok(vertices)
}
