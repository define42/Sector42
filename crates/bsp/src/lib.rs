//! Static world geometry and collision from Quake BSP29 and BSP2 maps in PACK archives or standalone.
//! All offsets and indices are checked before use. Limits also bound expansion
//! when many faces or texture entries alias the same input bytes.

mod arena;
mod collision;
mod entities;
pub mod ibsp;
mod lightmap;
mod texture;

pub use arena::Pickup;
pub use collision::{Hulls, Trace};

#[derive(Debug)]
pub struct Level {
    pub name: String,
    /// Unindexed triangles, counterclockwise when viewed from the front.
    pub vertices: Vec<Vertex>,
    pub textures: Vec<Texture>,
    /// Linear R8 light samples, 2048 pixels wide. The first texel is neutral.
    pub lightmap: Vec<u8>,
    /// Player origin in Quake units, +Z up. Eye height is additional.
    pub spawn: [f32; 3],
    /// Degrees counterclockwise from +X toward +Y.
    pub yaw: f32,
    /// Optional world collision trees in original Quake coordinates.
    pub hulls: Option<Hulls>,
    /// Locations of items, monsters and player starts. No game code is executed.
    pub markers: Vec<[f32; 3]>,
}

#[derive(Debug, Copy, Clone)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// Repeat coordinates, with the texture origin at the top left.
    pub uv: [f32; 2],
    /// Atlas sample centers in texel units. Divide by the atlas size for UVs.
    pub light_uv: [f32; 2],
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
    load_selected(bytes, None, &[])
}

/// Lowercase IDs for maps with a player start. PAKs list "start" first, then
/// other IDs alphabetically. Standalone IDs are "bsp29" or "bsp2".
pub fn maps(bytes: &[u8]) -> Result<Vec<String>, String> {
    let archive = Archive::open(bytes)?;
    let mut budget = ENTITY_BUDGET;
    let ids: Vec<_> = archive
        .maps
        .into_iter()
        .filter_map(|(id, bsp)| read_map(bsp, &id, &mut budget).ok().map(|_| id))
        .collect();
    if ids.is_empty() {
        return Err("No BSP maps with player starts".into());
    }
    Ok(ids)
}

/// Import a map ID returned by [maps], retaining the containing PAK's palette.
pub fn load_map(bytes: &[u8], id: &str) -> Result<Level, String> {
    load_selected(bytes, Some(id), &[])
}

/// Borrow a PAK's 256-color RGB palette even when it contains no maps.
pub fn palette(bytes: &[u8]) -> Option<&[u8]> {
    Archive::open(bytes).ok()?.palette
}

/// Use a palette from a companion PAK when the selected archive has none.
/// Any other fallback size leaves the grayscale conversion in effect.
pub fn load_with_palette(bytes: &[u8], id: &str, fallback: &[u8]) -> Result<Level, String> {
    load_selected(bytes, Some(id), fallback)
}

fn load_selected(bytes: &[u8], selected: Option<&str>, fallback: &[u8]) -> Result<Level, String> {
    let archive = Archive::open(bytes)?;
    let mut budget = ENTITY_BUDGET;
    let mut error = "No matching playable BSP map".to_owned();
    for (id, bsp) in archive.maps {
        if selected.is_some_and(|choice| !id.eq_ignore_ascii_case(choice)) {
            continue;
        }
        let title = match id.as_str() {
            "bsp29" => "BSP29",
            "bsp2" => "BSP2",
            _ => &id,
        };
        // Pickup models and scenery can also use the BSP format.
        let (lumps, meta) = match read_map(bsp, title, &mut budget) {
            Ok(data) => data,
            Err(e) => {
                error = e;
                continue;
            }
        };
        let extended = bsp.starts_with(b"BSP2");
        // Node, clipnode and leaf widths. BSP2 expands both child indices
        // and bounding boxes while keeping the same world model record.
        let hulls = if extended {
            collision::decode::<44, 12, 44>(&lumps)?
        } else {
            collision::decode::<24, 8, 28>(&lumps)?
        };
        let palette = archive
            .palette
            .or((fallback.len() == 768).then_some(fallback));
        let textures = texture::decode(lumps[2], palette)?;
        let (vertices, lightmap) = if extended {
            geometry::<28, 8>(&lumps, &textures)?
        } else {
            geometry::<20, 4>(&lumps, &textures)?
        };
        return Ok(Level {
            name: meta.name,
            vertices,
            textures,
            lightmap,
            spawn: meta.spawn,
            yaw: meta.yaw,
            markers: meta.markers,
            hulls,
        });
    }
    Err(error)
}

// An archive can point many entries at the same BSP. Bound the total entity
// data examined when searching for a map with a player start.
const ENTITY_BUDGET: usize = 16 * 1024 * 1024;

fn read_map<'a>(
    bsp: &'a [u8],
    fallback_name: &str,
    budget: &mut usize,
) -> Result<([&'a [u8]; 15], entities::Metadata), String> {
    let header = range(bsp, 0, 4 + 15 * 8)?;
    if int(header, 0) != 29 && !header.starts_with(b"BSP2") {
        return Err("Expected a Quake BSP29, BSP2, or PACK archive".into());
    }
    let mut lumps = [&[][..]; 15];
    for (i, lump) in lumps.iter_mut().enumerate() {
        let section = section(bsp, header, 4 + 8 * i);
        *lump = if i == 8 {
            section.unwrap_or_default()
        } else {
            section?
        };
    }
    *budget = budget
        .checked_sub(lumps[0].len())
        .ok_or("Too much entity data")?;
    Ok((lumps, entities::read(lumps[0], fallback_name.to_string())?))
}

struct Archive<'a> {
    maps: Vec<(String, &'a [u8])>,
    palette: Option<&'a [u8]>,
}

impl<'a> Archive<'a> {
    fn open(bytes: &'a [u8]) -> Result<Self, String> {
        if !bytes.starts_with(b"PACK") {
            let id = if bytes.starts_with(b"BSP2") {
                "bsp2"
            } else {
                "bsp29"
            };
            return Ok(Self {
                maps: vec![(id.to_string(), bytes)],
                palette: None,
            });
        }
        let dir = section(bytes, range(bytes, 0, 12)?, 4)?;
        let entries = records::<64>(dir)?;
        if entries.len() > 65_536 {
            return Err("Too many files in PAK".into());
        }
        let mut maps = Vec::new();
        let mut palette = None;
        for entry in entries {
            let path = name(&entry[..56]).to_ascii_lowercase();
            if path == "gfx/palette.lmp" {
                palette = Some(range(section(bytes, entry, 56)?, 0, 768)?);
            } else if let Some(id) = path
                .strip_prefix("maps/")
                .and_then(|s| s.strip_suffix(".bsp"))
            {
                maps.push((id.to_string(), section(bytes, entry, 56)?));
            }
        }
        maps.sort_by(|(a, _), (b, _)| (a != "start", a).cmp(&(b != "start", b)));
        maps.dedup_by(|a, b| a.0 == b.0);
        Ok(Self { maps, palette })
    }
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

fn geometry<const FACE: usize, const EDGE: usize>(
    lumps: &[&[u8]; 15],
    textures: &[Texture],
) -> Result<(Vec<Vertex>, Vec<u8>), String> {
    let planes = records::<20>(lumps[1])?;
    let points = records::<12>(lumps[3])?;
    let info = records::<40>(lumps[6])?;
    let faces = records::<FACE>(lumps[7])?;
    let edges = records::<EDGE>(lumps[12])?;
    let surfedges = records::<4>(lumps[13])?;
    let world = records::<64>(lumps[14])?
        .first()
        .ok_or("Missing world model")?;
    let world_faces = faces
        .get(int(world, 56) as usize..)
        .and_then(|f| f.get(..int(world, 60) as usize))
        .ok_or("Invalid world face range")?;

    let mut atlas = lightmap::Atlas::new();
    let mut vertices = Vec::new();
    let mut budget = 1_000_000_usize;
    for face in world_faces {
        let (plane, side, first, count, mapping) = if FACE == 28 {
            (
                int(face, 0) as usize,
                int(face, 4) as usize,
                int(face, 8),
                int(face, 12) as usize,
                int(face, 16) as usize,
            )
        } else {
            (
                short(face, 0),
                short(face, 2),
                int(face, 4),
                short(face, 8),
                short(face, 10),
            )
        };
        let plane = planes.get(plane).ok_or("Invalid plane index")?;
        let sign = if side == 0 { 1.0 } else { -1.0 };
        let normal = point(plane, 0).map(|n| n * sign);
        if !(0.99..=1.01).contains(&dot(normal, normal)) {
            return Err("Invalid face normal".into());
        }
        let tex = info.get(mapping).ok_or("Invalid texinfo index")?;
        let texture = int(tex, 32) as usize;
        let material = textures.get(texture).ok_or("Invalid texture index")?;

        if count < 3 {
            return Err("Face with fewer than three edges".into());
        }
        budget = budget.checked_sub(count).ok_or("Map geometry too large")?;
        let boundary = surfedges
            .get(first as usize..)
            .and_then(|s| s.get(..count))
            .ok_or("Invalid face edge range")?;
        let vertex = |s: &[u8; 4]| -> Result<Vertex, String> {
            // Negative surfedges traverse the shared edge in reverse.
            let index = int(s, 0);
            let edge = edges
                .get(index.unsigned_abs() as usize)
                .ok_or("Invalid edge index")?;
            let offset = if index < 0 { EDGE / 2 } else { 0 };
            let start = if EDGE == 8 {
                int(edge, offset) as usize
            } else {
                short(edge, offset)
            };
            let position = point(points.get(start).ok_or("Invalid vertex index")?, 0);
            // Project once for the diffuse tile and the light sample grid.
            let st = [0, 16].map(|i| dot(position, point(tex, i)) + scalar(tex, i + 12));
            let uv = [
                st[0] / material.width as f32,
                st[1] / material.height as f32,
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
                light_uv: st.map(|x| x / 16.),
                texture,
            })
        };

        // BSP faces are convex. Build a triangle fan and orient it toward
        // the plane normal so the importer is independent of renderer culling.
        let base = vertices.len();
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
        // Both formats end each face with four styles and a lighting offset.
        let offset = int(face, FACE - 4) as usize;
        let samples = if int(tex, 36) & 1 == 0 {
            lumps[8].get(offset..).unwrap_or_default()
        } else {
            &[]
        };
        atlas.bake(&mut vertices[base..], samples, &face[FACE - 8..FACE - 4]);
    }
    if vertices.is_empty() {
        return Err("Map contains no world triangles".into());
    }
    Ok((vertices, atlas.pixels))
}
