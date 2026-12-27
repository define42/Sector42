//! First-frame MD3 mesh import. Coordinates stay in the model's native
//! (+X forward, +Y left, +Z up) space until the view model is positioned.

use crate::scene::Vertex;
use glam::{Affine3A, Mat3, Vec3, vec3};

#[derive(Default)]
pub(crate) struct Model {
    pub materials: Vec<String>,
    pub vertices: Vec<Vertex>,
}

pub(crate) fn load(bytes: &[u8]) -> Result<Model, String> {
    let mut model = Model::default();
    model.append(bytes, Affine3A::IDENTITY)?;
    Ok(model)
}

/// An optional barrel is attached only when the main mesh has a named socket.
pub(crate) fn load_with_barrel(bytes: &[u8], barrel: &[u8]) -> Result<Model, String> {
    if barrel.is_empty() {
        return load(bytes);
    }
    let mut model = Model::default();
    if let Some(socket) = model.append(bytes, Affine3A::IDENTITY)? {
        model.append(barrel, socket)?;
    }
    Ok(model)
}

// First-person hand files can have zero surfaces. Their tag_weapon places
// the gun in camera space (+X forward, +Y left, +Z up), in native map units.
fn hand_pose(bytes: &[u8]) -> Option<Affine3A> {
    let data = block(bytes).ok()?;
    let count = uint(data, 80);
    if uint(data, 4) != 15 || uint(data, 76) == 0 || count > 128 {
        return None;
    }
    let tags = records::<112>(data, 96, count).ok()?;
    let tag = tags.iter().find(|t| name(&t[..64]) == "tag_weapon")?;
    let pose = socket(tag).ok()?;
    (pose.translation.abs().max_element() < 100.).then_some(pose)
}

pub fn position_weapon(model: &mut Model, hand: &[u8], id: &str) {
    let pose = hand_pose(hand).or_else(|| {
        // Several of the included models have no hand file.
        let origin = match id {
            "gauntlet" => vec3(6., -6., -8.),
            "grenadel" => vec3(8., -6., -9.),
            "railgun" => vec3(10., -6., -10.),
            "lightning" => vec3(5., -6., -8.),
            "plasma" => vec3(9., -6., -10.),
            _ => return None,
        };
        Some(Affine3A::from_translation(origin))
    });
    let Some(pose) = pose else {
        return;
    };
    let mut front = 1.0_f32;
    for v in &mut model.vertices {
        let p = pose.transform_point3(v.pos.into());
        v.pos = [-p.y, p.z, p.x];
        front = front.max(p.x);
    }
    for v in &mut model.vertices {
        v.surface[2] = v.surface[1].max(1.);
        v.surface[1] = (v.pos[2] / front).clamp(0., 1.);
    }
}

// World MD3s use surface.y for the effect. The view pass moves it to
// surface.z so it can use surface.y for muzzle lighting instead.
fn effect(material: &str) -> f32 {
    match material {
        "models/weapons2/machinegun/sight" => 2.,
        "models/weapons2/railgun/energy" => 3.,
        "models/weapons2/railgun/glass" => 4.,
        "models/weapons2/shotgun/shotgun_laser" => 5.,
        "models/weapons2/bfg/bfgtube" => 6.,
        _ => 0.,
    }
}

// Both file and surface headers are 108 bytes with the same magic and
// relative end-offset field. All other field reads use checked records.
fn block(bytes: &[u8]) -> Result<&[u8], String> {
    if bytes.len() < 108 || !bytes.starts_with(b"IDP3") {
        return Err("Missing MD3 header".into());
    }
    let end = uint(bytes, 104);
    if end < 108 || end > bytes.len() {
        return Err("Invalid MD3 block length".into());
    }
    Ok(&bytes[..end])
}

fn uint(b: &[u8], at: usize) -> usize {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize
}

fn float(b: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn name(b: &[u8]) -> String {
    let end = b.iter().position(|&x| x == 0).unwrap_or(b.len());
    String::from_utf8_lossy(&b[..end])
        .trim()
        .replace('\\', "/")
        .to_ascii_lowercase()
}

fn records<const SIZE: usize>(
    data: &[u8],
    field: usize,
    count: usize,
) -> Result<&[[u8; SIZE]], String> {
    if count == 0 {
        return Ok(&[]);
    }
    let start = uint(data, field);
    if start < 108 {
        return Err("MD3 data overlaps its header".into());
    }
    let bytes = data
        .get(start..)
        .and_then(|tail| tail.get(..count.checked_mul(SIZE)?))
        .ok_or("Truncated MD3 records")?;
    Ok(bytes.as_chunks::<SIZE>().0)
}

fn socket(tag: &[u8; 112]) -> Result<Affine3A, String> {
    let point = |i| vec3(float(tag, i), float(tag, i + 4), float(tag, i + 8));
    let origin = point(64);
    let axes = Mat3::from_cols(point(76), point(88), point(100));
    if !origin.is_finite()
        || origin.abs().max_element() > 32768.
        || !axes.is_finite()
        || axes.to_cols_array().iter().any(|v| v.abs() > 128.)
        || axes.determinant().abs() < 1e-6
    {
        return Err("Invalid MD3 attachment transform".into());
    }
    // Exporters sometimes leave modeling scale in the basis vectors.
    let rotation = Mat3::from_cols(
        axes.x_axis.normalize(),
        axes.y_axis.normalize(),
        axes.z_axis.normalize(),
    );
    Ok(Affine3A::from_mat3_translation(rotation, origin))
}

impl Model {
    fn append(&mut self, bytes: &[u8], transform: Affine3A) -> Result<Option<Affine3A>, String> {
        let tags = self.pose(bytes, transform, 0, "")?;
        Ok(tags.into_iter().find(|t| t.0 == "tag_barrel").map(|t| t.1))
    }

    fn pose(
        &mut self,
        bytes: &[u8],
        transform: Affine3A,
        frame: usize,
        skin: &str,
    ) -> Result<Vec<(String, Affine3A)>, String> {
        let data = block(bytes)?;
        if uint(data, 4) != 15 {
            return Err("Expected MD3 version 15".into());
        }
        let (frames, tags, surfaces) = (uint(data, 76), uint(data, 80), uint(data, 84));
        if !(1..=1024).contains(&frames) || tags > 128 || !(1..=128).contains(&surfaces) {
            return Err("Invalid MD3 frame, tag or surface count".into());
        }
        records::<56>(data, 92, frames)?;
        let all_tags = records::<112>(data, 96, frames * tags)?;
        if frame >= frames {
            return Err("Invalid pose index".into());
        }
        let mut sockets = Vec::new();
        for tag in &all_tags[frame * tags..(frame + 1) * tags] {
            let id = name(&tag[..64]);
            if matches!(
                id.as_str(),
                "tag_barrel" | "tag_torso" | "tag_head" | "tag_weapon"
            ) {
                sockets.push((id, transform * socket(tag)?));
            }
        }

        let start = uint(data, 100);
        if start < 108 {
            return Err("Invalid MD3 surface start".into());
        }
        let mut tail = data.get(start..).ok_or("Invalid MD3 surfaces")?;
        let initial = self.vertices.len();
        for _ in 0..surfaces {
            let surface = block(tail)?;
            if uint(surface, 72) != frames {
                return Err("MD3 surface frame count mismatch".into());
            }
            self.surface(surface, frames, transform, frame, skin)?;
            tail = &tail[surface.len()..];
        }
        if self.vertices.len() == initial {
            return Err("MD3 has no triangles".into());
        }
        Ok(sockets)
    }

    fn surface(
        &mut self,
        data: &[u8],
        frames: usize,
        transform: Affine3A,
        frame: usize,
        skin: &str,
    ) -> Result<(), String> {
        let (skins, verts, tris) = (uint(data, 76), uint(data, 80), uint(data, 84));
        if skins > 256 || verts > 65_536 || tris > 131_072 - self.vertices.len() / 3 {
            return Err("MD3 geometry too large".into());
        }
        let triangles = records::<12>(data, 88, tris)?;
        let shaders = records::<68>(data, 92, skins)?;
        let coords = records::<8>(data, 96, verts)?;
        let points = records::<8>(data, 100, verts * frames)?;
        let points = &points[frame * verts..(frame + 1) * verts];
        if triangles.is_empty() {
            return Ok(());
        }

        // Shaders are alternative skins. Use the first, falling back to the
        // surface name when an external skin file normally supplies the path.
        let mut material = shaders.first().map(|s| name(&s[..64])).unwrap_or_default();
        let part = name(&data[4..68]);
        if let Some((_, path)) = skin
            .lines()
            .filter_map(|line| line.split_once(','))
            .find(|(k, _)| k.trim().eq_ignore_ascii_case(&part))
        {
            material = path.trim().to_ascii_lowercase();
        }
        if material.is_empty() {
            material = name(&data[4..68]);
        }
        let layer = self
            .materials
            .iter()
            .position(|s| s == &material)
            .unwrap_or(self.materials.len());
        if layer >= 64 {
            return Err("MD3 exceeds 64 material layers".into());
        }
        if layer == self.materials.len() {
            self.materials.push(material);
        }

        let shader = effect(&self.materials[layer]);
        let light = vec3(-0.45, 0.35, 0.82).normalize();
        for triangle in triangles {
            for at in [0, 4, 8] {
                let index = uint(triangle, at);
                let st = coords.get(index).ok_or("Invalid MD3 vertex index")?;
                let uv = [float(st, 0), float(st, 4)];
                if uv.iter().any(|v| !v.is_finite() || v.abs() > 1e5) {
                    return Err("Invalid MD3 texture coordinates".into());
                }
                // Packed positions are signed 16-bit integers in 1/64 units.
                let v = points[index];
                let p = Vec3::from_array(std::array::from_fn(|i| {
                    i16::from_le_bytes([v[i * 2], v[i * 2 + 1]]) as f32 / 64.
                }));
                // Low byte is the inclination, high byte the azimuth.
                let radians = std::f32::consts::TAU / 255.;
                let (s, c) = (v[6] as f32 * radians).sin_cos();
                let (y, x) = (v[7] as f32 * radians).sin_cos();
                let normal = transform
                    .transform_vector3(vec3(x * s, y * s, c))
                    .normalize_or_zero();
                let shade = 0.72 + 0.32 * light.dot(normal);
                self.vertices.push(Vertex {
                    pos: transform.transform_point3(p).to_array(),
                    uv,
                    color: [shade; 3],
                    surface: [layer as f32, shader, 0.],
                    light_uv: [0.5; 2],
                });
            }
        }
        Ok(())
    }
}

pub const POSES: usize = 8;

// The upper body and head use the moving local coordinate frames in the
// character files. Bake a short run cycle once, then draw one pose per step.
pub fn character(
    lower: &[u8],
    upper: &[u8],
    head: &[u8],
    gun: &[u8],
    barrel: &[u8],
    skin: &str,
    cfg: &str,
) -> Result<Model, String> {
    let clips: Vec<_> = cfg
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((
                fields.next()?.parse::<i32>().ok()?,
                fields.next()?.parse::<i32>().ok()?,
            ))
        })
        .collect();
    if clips.len() < 16
        || clips
            .iter()
            .any(|&(i, n)| !(0..1024).contains(&i) || n.unsigned_abs() > 1024)
    {
        return Err("Invalid animation table".into());
    }
    let run = clips[15].0 - (clips[13].0 - clips[6].0);
    let get = |tags: &[(String, Affine3A)], key: &str| {
        tags.iter()
            .find(|t| t.0 == key)
            .map(|t| t.1)
            .ok_or("Missing character joint")
    };
    let mut model = Model::default();
    for i in 0..POSES {
        let frame = run + (i as i32 * clips[15].1.abs()) / POSES as i32;
        let legs = model.pose(lower, Affine3A::IDENTITY, frame as usize, skin)?;
        let torso = model.pose(upper, get(&legs, "tag_torso")?, clips[11].0 as usize, skin)?;
        model.pose(head, get(&torso, "tag_head")?, 0, skin)?;
        let socket = model.append(gun, get(&torso, "tag_weapon")?)?;
        if let Some(transform) = socket
            && !barrel.is_empty()
        {
            model.append(barrel, transform)?;
        }
    }
    for v in &mut model.vertices {
        let [x, y, z] = v.pos;
        v.pos = [y / 32., (z - 22.) / 32., x / 32.];
        v.surface[2] = -5.;
    }
    Ok(model)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAG: usize = 108 + 56;
    const SURFACE: usize = TAG + 112;

    fn set(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn fixture(material: &str) -> Vec<u8> {
        let mut bytes = vec![0; SURFACE + 236];
        bytes[..4].copy_from_slice(b"IDP3");
        for (at, value) in [
            (4, 15),
            (76, 1),
            (80, 1),
            (84, 1),
            (92, 108),
            (96, TAG as u32),
            (100, SURFACE as u32),
            (104, SURFACE as u32 + 236),
        ] {
            set(&mut bytes, at, value);
        }
        // Rotate a quarter turn around +Z, then translate along X.
        bytes[TAG..TAG + 10].copy_from_slice(b"tag_barrel");
        for (at, value) in [(64, 10f32), (80, 1.), (88, -1.), (108, 1.)] {
            set(&mut bytes, TAG + at, value.to_bits());
        }
        let s = &mut bytes[SURFACE..];
        s[..4].copy_from_slice(b"IDP3");
        for (at, value) in [
            (72, 1),
            (76, 1),
            (80, 3),
            (84, 1),
            (88, 108),
            (92, 120),
            (96, 188),
            (100, 212),
            (104, 236),
            (112, 1),
            (116, 2),
        ] {
            set(s, at, value);
        }
        s[120..120 + material.len()].copy_from_slice(material.as_bytes());
        set(s, 196, 1f32.to_bits());
        set(s, 208, 1f32.to_bits());
        for (at, value) in [(212, 64i16), (222, -128), (232, 224)] {
            s[at..at + 2].copy_from_slice(&value.to_le_bytes());
        }
        s[226] = 127;
        bytes
    }

    #[test]
    fn hand_tag_positions_gun_without_renderable_hand_surfaces() {
        let mut hand = fixture("unused");
        hand[TAG..TAG + 10].copy_from_slice(b"tag_weapon");
        set(&mut hand, 84, 0);
        let mut gun = load(&fixture("models/weapons2/machinegun/sight")).unwrap();
        position_weapon(&mut gun, &hand, "machinegun");
        assert_eq!(gun.vertices[0].pos, [-1., 0., 10.]);
        assert_eq!(gun.vertices[0].surface[2], 2.);
        assert!(hand_pose(&hand[..TAG]).is_none());
        let mut custom = load(&fixture("custom")).unwrap();
        position_weapon(&mut custom, &[], "custom");
        assert_eq!(custom.vertices[0].surface[2], 0.);
    }

    #[test]
    fn imports_positions_uvs_normals_and_barrel_socket() {
        let bytes = fixture("Models\\Tool.TGA");
        let m = load_with_barrel(&bytes, &fixture("barrel")).unwrap();
        assert_eq!(m.materials, ["models/tool.tga", "barrel"]);
        let v = m.vertices;
        assert_eq!(v.len(), 6);
        assert_eq!(v[0].pos, [1., 0., 0.]);
        assert_eq!(v[1].pos, [0., -2., 0.]);
        assert_eq!(v[2].pos, [0., 0., 3.5]);
        assert_eq!(v[1].uv, [1., 0.]);
        assert_eq!(v[2].uv, [0., 1.]);
        assert!(v[0].color[0] > v[1].color[0]);
        assert_eq!(v[3].pos, [10., 1., 0.]);
        assert_eq!(v[4].pos, [12., 0., 0.]);
        assert_eq!(v[5].surface, [1., 0., 0.]);
        assert_eq!(load_with_barrel(&bytes, &bytes).unwrap().materials.len(), 1);
        assert_eq!(load_with_barrel(&bytes, &[]).unwrap().vertices.len(), 3);
    }

    #[test]
    fn rejects_truncation_bad_counts_nonfinite_data_and_indices() {
        let bytes = fixture("tool");
        for end in 0..bytes.len() {
            assert!(load(&bytes[..end]).is_err());
        }
        for at in [
            0,
            4,
            76,
            80,
            84,
            92,
            96,
            100,
            104,
            TAG + 64,
            SURFACE + 84,
            SURFACE + 88,
            SURFACE + 104,
            SURFACE + 108,
            SURFACE + 188,
        ] {
            let mut bad = bytes.clone();
            set(&mut bad, at, u32::MAX);
            assert!(load(&bad).is_err(), "corruption at {at}");
        }
    }

    #[test]
    fn material_limit_applies_across_both_meshes() {
        let mut bytes = fixture("surface");
        let mut surface = bytes.split_off(SURFACE);
        for id in 0..64 {
            surface[127..129].copy_from_slice(format!("{id:02}").as_bytes());
            bytes.extend_from_slice(&surface);
        }
        let len = bytes.len() as u32;
        set(&mut bytes, 84, 64);
        set(&mut bytes, 104, len);
        assert_eq!(load(&bytes).unwrap().materials.len(), 64);
        assert!(load_with_barrel(&bytes, &fixture("extra")).is_err());
    }
}
