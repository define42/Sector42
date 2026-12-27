//! Render data shared by generated and imported worlds. Metres, +Y up, -Z forward.
use bytemuck::{Pod, Zeroable};
use glam::{Vec3, vec3};
use sector42_physics::Aabb;

pub const TILE: usize = 128;
pub const LAYER_BYTES: usize = TILE * TILE * 4;
pub const MAX_LAYERS: usize = 256;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 3],
    // Array layer, self illumination, pickup number (zero for static geometry).
    pub surface: [f32; 3],
}

pub struct Scene {
    pub vertices: Vec<Vertex>,
    pub pixels: Vec<u8>,
    pub solids: Vec<Aabb>,
    pub spawn: Vec3,
    pub yaw: f32,
    pub name: String,
    pub fly: bool,
}

impl Scene {
    pub fn from_quake(bytes: &[u8]) -> Result<Self, String> {
        let map = sector42_bsp::load(bytes)?;
        if map.textures.len() > MAX_LAYERS {
            return Err(format!(
                "This renderer supports up to {MAX_LAYERS} map textures."
            ));
        }
        let mut pixels = Vec::with_capacity(map.textures.len() * LAYER_BYTES);
        // Texture arrays require uniformly sized layers. Keep the original repeat UVs.
        for tex in map.textures {
            let (w, h) = (tex.width as usize, tex.height as usize);
            for y in 0..TILE {
                for x in 0..TILE {
                    let i = (y * h / TILE * w + x * w / TILE) * 4;
                    pixels.extend_from_slice(&tex.rgba[i..i + 4]);
                }
            }
        }
        let convert = |[x, y, z]: [f32; 3]| vec3(-y, z, -x);
        let vertices = map
            .vertices
            .into_iter()
            .map(|v| Vertex {
                pos: (convert(v.position) / 32.).to_array(),
                uv: v.uv,
                color: [0.83 + 0.26 * convert(v.normal).dot(vec3(0.5, 0.8, 0.3)); 3],
                surface: [v.texture as f32, 0., 0.],
            })
            .collect();
        Ok(Self {
            vertices,
            pixels,
            solids: Vec::new(),
            name: map.name,
            spawn: (convert(map.spawn) + Vec3::Y * 22.) / 32. - Vec3::Y * 1.65,
            yaw: -map.yaw.to_radians(),
            fly: true,
        })
    }
}
