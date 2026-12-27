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
    pub light_uv: [f32; 2],
}

pub struct Scene {
    pub vertices: Vec<Vertex>,
    pub pixels: Vec<u8>,
    pub lightmap: Vec<u8>,
    pub solids: Vec<Aabb>,
    pub spawn: Vec3,
    pub yaw: f32,
    pub name: String,
    pub imported: bool,
    pub ibsp: bool,
    pub hulls: Option<sector42_bsp::Hulls>,
    pub markers: Vec<Vec3>,
}

impl Scene {
    pub fn from_ibsp(map: sector42_bsp::ibsp::Level, pixels: Vec<u8>) -> Result<Self, String> {
        let count = map.materials.len();
        if count == 0 || count > MAX_LAYERS || pixels.len() != count * LAYER_BYTES {
            return Err("Invalid arena texture layers".into());
        }
        let &(origin, angle) = map.spawns.first().ok_or("Arena needs a player spawn")?;
        let mut vertices: Vec<_> = map
            .vertices
            .into_iter()
            .map(|v| Vertex {
                pos: crate::walk::world(v.position).to_array(),
                uv: v.uv,
                light_uv: v.light_uv,
                color: [1.; 3],
                surface: [v.texture as f32, 0., 0.],
            })
            .collect();
        crate::combat::meshes(&mut vertices);
        let markers = map.markers.into_iter().map(crate::walk::world).collect();
        Ok(Self {
            vertices,
            pixels,
            lightmap: map.lightmap,
            solids: Vec::new(),
            spawn: crate::walk::world(origin),
            yaw: -angle.to_radians(),
            name: map.name,
            imported: true,
            ibsp: true,
            hulls: map.hulls.blocks_players().then_some(map.hulls),
            markers,
        })
    }

    pub fn from_quake(map: sector42_bsp::Level) -> Result<Self, String> {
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
        let mut vertices: Vec<Vertex> = map
            .vertices
            .into_iter()
            .map(|v| Vertex {
                pos: (convert(v.position) / 32.).to_array(),
                uv: v.uv,
                light_uv: v.light_uv,
                color: [0.83 + 0.26 * convert(v.normal).dot(vec3(0.5, 0.8, 0.3)); 3],
                surface: [v.texture as f32, 0., 0.],
            })
            .collect();
        crate::combat::meshes(&mut vertices);
        Ok(Self {
            vertices,
            pixels,
            lightmap: map.lightmap,
            solids: Vec::new(),
            name: map.name,
            spawn: crate::walk::world(map.spawn),
            yaw: -map.yaw.to_radians(),
            imported: true,
            ibsp: false,
            hulls: map.hulls,
            markers: map.markers.into_iter().map(crate::walk::world).collect(),
        })
    }
}

#[test]
fn imports_without_collision_keep_free_flight() {
    let level = sector42_bsp::Level {
        name: "Flight test".to_string(),
        lightmap: vec![128; 2048],
        vertices: vec![
            sector42_bsp::Vertex {
                position: [64., 32., 16.],
                normal: [0., 0., 1.],
                uv: [1., 0.],
                texture: 0,
                light_uv: [0.5; 2],
            };
            3
        ],
        textures: vec![sector42_bsp::Texture {
            name: "flat".to_string(),
            width: 1,
            height: 1,
            rgba: vec![42, 12, 8, 255],
        }],
        spawn: [32., 0., 0.],
        yaw: 90.,
        hulls: None,
        markers: vec![],
    };
    let scene = Scene::from_quake(level).unwrap();
    assert_eq!(scene.pixels.len(), LAYER_BYTES);
    assert_eq!(scene.lightmap.len(), 2048);
    assert_eq!(scene.vertices[0].pos, [-1., 0.5, -2.]);
    let mut sim = crate::simulation::Simulation::new(scene);
    assert!(!sim.can_hunt());
    sim.update(0.1, 1);
    let eye = sim.camera(1., 0.)[8];
    assert!((eye[0] + 0.7).abs() < 0.001);
    assert!(sim.bearing().is_nan());
}
