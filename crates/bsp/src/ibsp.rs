//! Static meshes from IBSP version 46. No game code or shader scripts run.
//! The caller resolves the material paths using its own content sources.

use super::entities::{position, token};
use super::{Hulls, Vertex, dot, int, name, point, range, records, scalar, section};

#[derive(Debug)]
pub struct Level {
    pub name: String,
    /// Unindexed triangles in original +Z-up coordinates.
    pub vertices: Vec<Vertex>,
    /// Lowercase paths, indexed by Vertex::texture.
    pub materials: Vec<String>,
    /// RGBA8, 2048 pixels wide. Vertex::light_uv is in atlas texels.
    pub lightmap: Vec<u8>,
    /// Player origin and yaw in degrees.
    pub spawns: Vec<([f32; 3], f32)>,
    pub markers: Vec<[f32; 3]>,
    pub hulls: Hulls,
}

const TILE: usize = 128;
const STRIDE: usize = 2048;
const PER_ROW: usize = STRIDE / TILE;
const TILE_BYTES: usize = TILE * TILE * 3;
const MAX_TILES: usize = PER_ROW * PER_ROW - 1;

/// Decode a standalone IBSP, such as a maps/*.bsp entry from a PK3.
pub fn load(bytes: &[u8]) -> Result<Level, String> {
    let header = range(bytes, 0, 8 + 17 * 8)?;
    if &header[..4] != b"IBSP" || int(header, 4) != 46 {
        return Err("Expected IBSP version 46".into());
    }
    let lump = |i: usize| section(bytes, header, 8 + i * 8);
    let mut level = Level {
        name: "IBSP46".into(),
        vertices: Vec::new(),
        materials: Vec::new(),
        lightmap: Vec::new(),
        spawns: Vec::new(),
        markers: Vec::new(),
        hulls: Hulls::from_ibsp(bytes)?,
    };
    level.entities(lump(0)?)?;
    let shaders = records::<72>(lump(1)?)?;
    let world = records::<40>(lump(7)?)?
        .first()
        .ok_or("Missing IBSP world")?;
    let points = records::<44>(lump(10)?)?;
    let indices = records::<4>(lump(11)?)?;
    let faces = span(records::<104>(lump(13)?)?, world, 24)?;
    let lights = lump(14).unwrap_or_default();
    let tiles = (lights.len() / TILE_BYTES).min(MAX_TILES);
    level.lightmap = atlas(lights, tiles);

    // Bound the total expanded work, including duplicated and degenerate faces.
    let mut budget = 2_400_000_usize;
    if faces.len() > 262_144 || shaders.len() > 65_536 {
        return Err("IBSP world too large".into());
    }
    let mut materials = vec![None; shaders.len()];
    for face in faces {
        // Flares (type 4) are point effects, not surfaces.
        let kind = int(face, 8);
        if !matches!(kind, 1..=3) {
            continue;
        }
        let shader = int(face, 0) as usize;
        let material = shaders.get(shader).ok_or("Invalid IBSP material index")?;
        // Sky, nodraw, hint and skip geometry have no diffuse surface.
        if int(material, 64) & (4 | 0x80 | 0x100 | 0x200) != 0 {
            continue;
        }
        let base = level.vertices.len();
        let texture = materials[shader].unwrap_or(level.materials.len());
        let source = span(points, face, 12)?;
        let tile = int(face, 28) as usize;
        let vertex = |i: usize| -> Result<Vertex, String> {
            let raw = source.get(i).ok_or("Invalid IBSP mesh vertex")?;
            let position = point(raw, 0);
            // Some old compilers leave huge finite offsets on tiled faces.
            // Retain the fractional repeat without relaxing position checks.
            let uv = [scalar(raw, 12), scalar(raw, 16)]
                .map(|v| if v.abs() > 1e7 { v.fract() } else { v });
            let normal = point(raw, 28);
            if position
                .iter()
                .chain(&uv)
                .chain(&normal)
                .any(|x| !x.is_finite() || x.abs() > 1e7)
            {
                return Err("Invalid IBSP vertex data".into());
            }
            let mut light_uv = [0.5; 2];
            if tile < tiles {
                // Stored atlas coordinates already include the half-texel shift.
                let origin = [(tile + 1) % PER_ROW, (tile + 1) / PER_ROW];
                for axis in 0..2 {
                    let p = scalar(raw, 20 + 4 * axis) * TILE as f32;
                    if p.is_finite() {
                        light_uv[axis] =
                            (origin[axis] * TILE) as f32 + p.clamp(0.5, TILE as f32 - 0.5);
                    }
                }
            }
            Ok(Vertex {
                position,
                normal,
                uv,
                light_uv,
                texture,
            })
        };
        if kind == 2 {
            let (w, h) = (int(face, 96) as usize, int(face, 100) as usize);
            if ![w, h]
                .into_iter()
                .all(|n| (3..=129).contains(&n) && n % 2 == 1)
                || w * h != source.len()
            {
                return Err("Invalid IBSP patch dimensions".into());
            }
            let count = (w / 2) * (h / 2) * STEPS * STEPS * 6;
            budget = budget.checked_sub(count).ok_or("IBSP patches too large")?;
            let control = (0..source.len())
                .map(vertex)
                .collect::<Result<Vec<_>, _>>()?;
            for y in (0..h - 2).step_by(2) {
                for x in (0..w - 2).step_by(2) {
                    level.patch(&control[y * w + x..], w);
                }
            }
        } else {
            // Both polygon and triangle mesh indices are relative to the face.
            let mesh = span(indices, face, 20)?;
            budget = budget
                .checked_sub(mesh.len())
                .ok_or("IBSP mesh too large")?;
            let (triangles, tail) = mesh.as_chunks::<3>();
            if !tail.is_empty() {
                return Err("Incomplete IBSP triangle".into());
            }
            for tri in triangles {
                let [a, b, c] = tri.map(|index| vertex(int(&index, 0) as usize));
                level.triangle([a?, b?, c?]);
            }
        }
        // Defer material allocation until a visible triangle used the path.
        if level.vertices.len() > base && materials[shader].is_none() {
            let path = name(&material[..64])
                .replace('\\', "/")
                .to_ascii_lowercase();
            let id = level
                .materials
                .iter()
                .position(|p| p == &path)
                .unwrap_or(texture);
            if id == texture {
                if id >= 256 {
                    return Err("More than 256 visible IBSP materials".into());
                }
                level.materials.push(path);
            } else {
                for v in &mut level.vertices[base..] {
                    v.texture = id;
                }
            }
            materials[shader] = Some(id);
        }
    }
    if level.vertices.is_empty() {
        return Err("IBSP contains no visible world geometry".into());
    }
    Ok(level)
}

fn span<'a, T>(data: &'a [T], record: &[u8], at: usize) -> Result<&'a [T], String> {
    data.get(int(record, at) as usize..)
        .and_then(|tail| tail.get(..int(record, at + 4) as usize))
        .ok_or_else(|| "Invalid IBSP record range".to_string())
}

fn atlas(bytes: &[u8], count: usize) -> Vec<u8> {
    // Tile zero is neutral for unlit, vertex-lit and missing lightmaps.
    let height = if count == 0 {
        1
    } else {
        (count / PER_ROW + 1) * TILE
    };
    let mut pixels = [128, 128, 128, 255].repeat(STRIDE * height);
    for (i, tile) in bytes
        .as_chunks::<TILE_BYTES>()
        .0
        .iter()
        .take(count)
        .enumerate()
    {
        let x = (i + 1) % PER_ROW * TILE;
        let y = (i + 1) / PER_ROW * TILE;
        for (dy, row) in tile.as_chunks::<{ TILE * 3 }>().0.iter().enumerate() {
            let start = ((y + dy) * STRIDE + x) * 4;
            for (dst, src) in pixels[start..]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(row.as_chunks::<3>().0)
            {
                dst[..3].copy_from_slice(src);
            }
        }
    }
    pixels
}

// Adjacent biquadratic pieces share an edge. A fixed sample count keeps the
// vertices on both sides coincident even when their other edges differ.
const STEPS: usize = 4;
fn basis(i: usize) -> [f32; 3] {
    let t = i as f32 / STEPS as f32;
    [(1. - t) * (1. - t), 2. * t * (1. - t), t * t]
}

impl Level {
    fn patch(&mut self, control: &[Vertex], stride: usize) {
        let mut previous = [control[0]; STEPS + 1];
        for row in 0..=STEPS {
            let mut current = previous;
            for (col, out) in current.iter_mut().enumerate() {
                let mut v = Vertex {
                    position: [0.; 3],
                    normal: [0.; 3],
                    uv: [0.; 2],
                    light_uv: [0.; 2],
                    texture: control[0].texture,
                };
                for (j, b) in basis(row).into_iter().enumerate() {
                    for (i, a) in basis(col).into_iter().enumerate() {
                        let p = control[j * stride + i];
                        let weight = a * b;
                        for c in 0..3 {
                            v.position[c] += p.position[c] * weight;
                            v.normal[c] += p.normal[c] * weight;
                        }
                        for c in 0..2 {
                            v.uv[c] += p.uv[c] * weight;
                            v.light_uv[c] += p.light_uv[c] * weight;
                        }
                    }
                }
                *out = v;
            }
            if row > 0 {
                for x in 0..STEPS {
                    self.triangle([previous[x], previous[x + 1], current[x]]);
                    self.triangle([current[x], previous[x + 1], current[x + 1]]);
                }
            }
            previous = current;
        }
    }

    fn triangle(&mut self, mut tri: [Vertex; 3]) {
        let delta = |i: usize| std::array::from_fn(|c| tri[i].position[c] - tri[0].position[c]);
        let [a, b, c] = delta(1);
        let [x, y, z] = delta(2);
        let cross = [b * z - c * y, c * x - a * z, a * y - b * x];
        let length = dot(cross, cross).sqrt();
        if length < 1e-6 {
            return;
        }
        let flip = tri.iter().map(|v| dot(cross, v.normal)).sum::<f32>() < 0.;
        let sign = if flip {
            tri.swap(1, 2);
            -1.
        } else {
            1.
        };
        for v in &mut tri {
            let norm = dot(v.normal, v.normal).sqrt();
            v.normal = if norm > 1e-6 {
                v.normal.map(|n| n / norm)
            } else {
                cross.map(|n| n * sign / length)
            };
        }
        self.vertices.extend(tri);
    }

    fn entities(&mut self, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() > 4 * 1024 * 1024 {
            return Err("IBSP entity list too large".into());
        }
        let text = String::from_utf8_lossy(bytes);
        let mut input = text.trim_end_matches(char::from(0));
        loop {
            match token(&mut input)? {
                "" => break,
                "{" => {}
                _ => return Err("Expected IBSP entity".into()),
            }
            let (mut class, mut title, mut origin, mut angle) = ("", "", "", "0");
            loop {
                let key = token(&mut input)?;
                if key == "}" {
                    break;
                }
                if key.is_empty() {
                    return Err("Unclosed IBSP entity".into());
                }
                let value = token(&mut input)?;
                match key {
                    "classname" => class = value,
                    "origin" => origin = value,
                    "message" => title = value,
                    "angle" => angle = value,
                    "angles" => angle = value.split_whitespace().nth(1).unwrap_or("0"),
                    _ => {}
                }
            }
            if class == "worldspawn" && !title.trim().is_empty() {
                self.name = title.trim().chars().take(80).collect();
            }
            let Ok(p) = position(origin) else {
                continue;
            };
            let spawn = matches!(
                class,
                "info_player_start"
                    | "info_player_deathmatch"
                    | "team_CTF_redplayer"
                    | "team_CTF_blueplayer"
                    | "team_CTF_redspawn"
                    | "team_CTF_bluespawn"
            );
            if spawn && self.spawns.len() < 4096 {
                let yaw = angle
                    .trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|n| n.abs() < 1e7)
                    .unwrap_or(0.);
                self.spawns.push((p, yaw));
            }
            if self.markers.len() < 4096
                && (spawn
                    || class.starts_with("item_")
                    || class.starts_with("weapon_")
                    || class.starts_with("ammo_")
                    || class.starts_with("team_")
                    || class == "target_location")
            {
                self.markers.push(p);
            }
        }
        if self.spawns.is_empty() {
            return Err("IBSP has no player starts".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(bytes: &mut [u8], at: usize, n: i32) {
        bytes[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }

    fn fixture() -> Vec<u8> {
        let mut lumps: [Vec<u8>; 17] = Default::default();
        lumps[0] = br#"
            { "classname" "worldspawn" "message" "Test garden" }
            { "classname" "info_player_deathmatch" "angle" "90" "origin" "0 0 24" }
            { "classname" "info_player_start" "angles" "0 180 0" "origin" "32 16 24" }
            { "classname" "item_core" "origin" "4 6 8" }
        "#
        .to_vec();
        lumps[1] = vec![0; 72 * 3];
        lumps[1][..12].copy_from_slice(b"Textures/Pad");
        lumps[1][72..84].copy_from_slice(b"textures/pad");
        write(&mut lumps[1], 144 + 64, 0x80);
        lumps[7] = vec![0; 40];
        write(&mut lumps[7], 28, 4);
        for y in 0..3 {
            for x in 0..3 {
                let z = if x == 1 && y == 1 { 4. } else { 0. };
                let v = [
                    x as f32,
                    y as f32,
                    z,
                    x as f32,
                    y as f32,
                    0.5 / 128.,
                    0.5 / 128.,
                    0.,
                    0.,
                    1.,
                    0.,
                ];
                lumps[10].extend(v.into_iter().flat_map(f32::to_le_bytes));
            }
        }
        lumps[11] = [0i32, 3, 1]
            .into_iter()
            .flat_map(i32::to_le_bytes)
            .collect();
        for (shader, kind) in [(0, 1), (1, 3), (0, 2), (2, 1)] {
            let mut face = [0; 104];
            write(&mut face, 0, shader);
            write(&mut face, 8, kind);
            write(&mut face, 16, 9);
            write(&mut face, 24, 3);
            write(&mut face, 28, if kind == 3 { -1 } else { 0 });
            write(&mut face, 96, 3);
            write(&mut face, 100, 3);
            lumps[13].extend(face);
        }
        lumps[14] = [15, 30, 45].repeat(TILE * TILE);
        let mut bsp = vec![0; 144];
        bsp[..4].copy_from_slice(b"IBSP");
        write(&mut bsp, 4, 46);
        for (i, lump) in lumps.into_iter().enumerate() {
            let start = bsp.len() as i32;
            write(&mut bsp, 8 + 8 * i, start);
            write(&mut bsp, 12 + 8 * i, lump.len() as i32);
            bsp.extend(lump);
        }
        bsp
    }

    #[test]
    fn imports_mesh_patch_lights_and_starts() {
        let m = load(&fixture()).unwrap();
        assert_eq!(m.name, "Test garden");
        assert_eq!(m.spawns, [([0., 0., 24.], 90.), ([32., 16., 24.], 180.)]);
        assert!(m.markers.contains(&[4., 6., 8.]));
        assert_eq!(m.materials, ["textures/pad"]);
        assert_eq!(m.vertices.len(), 6 + STEPS * STEPS * 6);
        assert!(m.vertices.iter().all(|v| v.texture == 0));
        assert_eq!(m.vertices[1].position, [1., 0., 0.]); // corrected winding
        assert!(
            m.vertices
                .iter()
                .any(|v| v.position == [1., 1., 1.] && v.uv == [1., 1.])
        );
        assert_eq!(m.vertices[0].light_uv, [128.5, 0.5]);
        assert_eq!(m.vertices[3].light_uv, [0.5, 0.5]);
        assert_eq!(&m.lightmap[..4], &[128, 128, 128, 255]);
        assert_eq!(&m.lightmap[512..516], &[15, 30, 45, 255]);
    }

    #[test]
    fn rejects_bad_indices_dimensions_and_versions() {
        let mut b = fixture();
        let indices = int(&b, 8 + 11 * 8) as usize;
        write(&mut b, indices, -1);
        assert!(load(&b).unwrap_err().contains("vertex"));
        write(&mut b, indices, 0);
        let patch = int(&b, 8 + 13 * 8) as usize + 2 * 104;
        write(&mut b, patch + 96, i32::MAX);
        assert!(load(&b).unwrap_err().contains("patch"));
        write(&mut b, 4, 47);
        assert!(load(&b).unwrap_err().contains("version"));
        assert!(load(&b[..140]).is_err());
    }
}
