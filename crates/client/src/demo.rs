//! Relay Station, an original small traversal course built from solid boxes,
//! decorative beams, textured panels and a distant ring of rock formations.
use crate::{
    scene::{Scene, Vertex},
    textures,
};
use glam::{Vec3, vec3};
use sector42_physics::Aabb;

pub const SHARDS: [Vec3; 3] = [
    vec3(0., 1.4, 2.),
    vec3(-10., 2.3, -10.),
    vec3(11., 2.0, -9.),
];

#[derive(Clone, Copy)]
struct Material {
    tile: u8,
    tint: Vec3,
    glow: f32,
}
const fn mat(tile: u8, tint: Vec3) -> Material {
    Material {
        tile,
        tint,
        glow: 0.,
    }
}
const fn light(tint: Vec3) -> Material {
    Material {
        tile: 0,
        tint,
        glow: 1.,
    }
}
const STEEL: Material = mat(1, vec3(0.52, 0.57, 0.70));
const DARK: Material = mat(1, vec3(0.24, 0.27, 0.37));
const IVORY: Material = mat(1, vec3(1.14, 1.08, 1.08));
const RUST: Material = mat(1, vec3(1.28, 0.43, 0.12));
const AMBER: Material = light(vec3(1.35, 0.54, 0.11));
const ICE: Material = light(vec3(0.38, 1.2, 1.4));
const FLOOR: Material = mat(2, vec3(0.65, 0.69, 0.8));
const fn tile(t: u8) -> Material {
    mat(t, Vec3::ONE)
}

pub fn station() -> Scene {
    let mut scene = Scene {
        vertices: vec![],
        pixels: textures::generate(),
        lightmap: vec![128; 2048],
        solids: vec![],
        spawn: vec3(0., 0., 14.),
        yaw: 0.,
        name: "Relay Station".into(),
        imported: false,
        ibsp: false,
        hulls: None,
        markers: vec![],
    };
    scene.platforms();
    scene.facades();
    scene.gate();
    for (i, p) in SHARDS.into_iter().enumerate() {
        scene.shard(i + 1, p);
    }
    // The depth buffer can reject distant surfaces behind the station.
    scene.skyline();
    crate::combat::meshes(&mut scene.vertices);
    scene
}

impl Scene {
    fn quad(&mut self, p: [Vec3; 4], repeat: [f32; 2], m: Material) {
        let n = (p[1] - p[0]).cross(p[3] - p[0]).normalize_or_zero();
        let sun = n.dot(vec3(0.85, 0.51, -0.15)).max(0.);
        let sky = 0.73 + 0.21 * n.y + 0.09 * n.z;
        let shade = vec3(0.93, 0.97, 1.25) * sky + vec3(0.79, 0.36, 0.14) * sun;
        let [w, h] = repeat;
        let uv = [[0., 0.], [0., h], [w, h], [w, 0.]];
        for i in [0, 1, 2, 0, 2, 3] {
            let occlusion = if (i == 1 || i == 2) && n.y.abs() < 0.1 {
                0.8
            } else {
                1.
            };
            let color = m.tint * (shade * occlusion).lerp(Vec3::ONE, m.glow);
            self.vertices.push(Vertex {
                light_uv: [0.5; 2],
                pos: p[i].to_array(),
                uv: uv[i],
                color: color.to_array(),
                surface: [m.tile as f32, m.glow, 0.],
            });
        }
    }

    fn panel(&mut self, c: Vec3, u: Vec3, v: Vec3, m: Material) {
        self.quad([c - u + v, c - u - v, c + u - v, c + u + v], [1., 1.], m);
    }

    // Centre and full dimensions. A separate solid() call opts into collision.
    fn block(&mut self, c: Vec3, s: Vec3, m: Material) {
        let x = Vec3::X * s.x * 0.5;
        let y = Vec3::Y * s.y * 0.5;
        let z = Vec3::Z * s.z * 0.5;
        for (center, u, v) in [
            (c + z, x, y),
            (c - z, -x, y),
            (c + x, -z, y),
            (c - x, z, y),
            (c + y, x, -z),
            (c - y, x, z),
        ] {
            let period = if m.tile == 2 { 1.5 } else { 2.8 };
            let repeat = if m.tile == 1 || m.tile == 2 {
                [u, v].map(|d| (d.length() * 2. / period).round().max(1.))
            } else {
                [1., 1.]
            };
            self.quad(
                [
                    center - u + v,
                    center - u - v,
                    center + u - v,
                    center + u + v,
                ],
                repeat,
                m,
            );
        }
    }
    fn solid(&mut self, c: Vec3, s: Vec3, m: Material) {
        self.block(c, s, m);
        self.solids.push(Aabb {
            min: c - s * 0.5,
            max: c + s * 0.5,
        });
    }
    fn beam(&mut self, a: Vec3, b: Vec3, r: f32, m: Material) {
        let dir = (b - a).normalize();
        let u = dir.any_orthonormal_vector() * r;
        let v = u.cross(dir);
        for (i, j) in [(u, v), (v, -u), (-u, -v), (-v, u)] {
            self.quad([a + i + j, a + i - j, b + i - j, b + i + j], [1., 1.], m);
        }
    }

    fn platforms(&mut self) {
        self.solid(vec3(0., -0.6, 14.), vec3(13., 1.2, 10.), FLOOR);
        self.solid(vec3(0., -0.6, 7.), vec3(5., 1.2, 4.), FLOOR);
        self.solid(vec3(0., -0.65, 0.), vec3(28., 1.3, 10.), FLOOR);
        self.solid(vec3(0., -0.65, -9.5), vec3(28., 1.3, 9.), FLOOR);
        // Landing strip and embedded guide lights.
        for side in [-1., 1.] {
            for j in 0..8 {
                let z = 11.6 - j as f32 * 1.94;
                let x = side * 1.52;
                self.block(vec3(x, 0.012, z), vec3(0.17, 0.03, 1.89), DARK);
                self.block(vec3(x, 0.03, z), vec3(0.064, 0.012, 1.39), AMBER);
                self.block(
                    vec3(x + side * 0.21, 0.01, z),
                    vec3(0.06, 0.018, 1.91),
                    RUST,
                );
            }
            for z in [5., 9.] {
                self.block(vec3(side * 8., -2.45, z - 1.), vec3(1.6, 4., 1.5), DARK);
            }
            self.rail(vec3(side * 2.39, 0., 5.), Vec3::Z, 4.);
            self.rail(vec3(side * 2.5, 0., 9.1), Vec3::X * side, 3.8);
            self.rail(vec3(side * 6.37, 0., 9.), Vec3::Z, 10.);
            self.rail(vec3(side * 13.85, 0., -14.), Vec3::Z, 19.);
            self.rail(vec3(side * 2.5, 0., 4.9), Vec3::X * side, 11.3);
            // Reinforced platform edges.
            self.block(vec3(side * 8.15, -0.38, 5.04), vec3(11.6, 0.62, 0.2), DARK);
            self.block(vec3(side * 8.15, -0.2, 5.16), vec3(11.6, 0.07, 0.05), AMBER);
        }
        self.rail(vec3(-6.4, 0., 18.88), Vec3::X, 12.8);
        self.rail(vec3(-13.8, 0., -13.88), Vec3::X, 27.6);
        for z in [6., 9.9, 13.] {
            self.panel(
                vec3(0., 0.012, z),
                Vec3::X * 0.60,
                -Vec3::Z * 0.78,
                mat(7, vec3(0.96, 0.83, 0.63)),
            );
        }
        // Steps up to two independent side platforms.
        for (x, z, count) in [(-10., -10., 3), (11., -9., 2)] {
            for i in 0..count {
                let h = 0.3 * (i + 1) as f32;
                let w = 7. - i as f32 * 0.94;
                self.solid(vec3(x, h / 2., z), vec3(w, h, w), STEEL);
                self.block(
                    vec3(x, h - 0.11, z + w / 2. + 0.01),
                    vec3(w, 0.055, 0.02),
                    ICE,
                );
            }
        }
        for (x, y, z, s) in [
            (-4.3, 0., 3.4, 1.46),
            (-5.95, 0., 3.55, 1.65),
            (-5.8, 1.65, 3.55, 1.1),
            (5.1, 0., 2.4, 1.6),
            (6.75, 0., 2.4, 1.6),
            (6.8, 1.6, 2.4, 1.32),
            (-5., 0., -8., 1.8),
            (5., 0., -6., 1.8),
            (4.9, 0., -8., 1.5),
            (3.8, 0., 14., 1.4),
            (-4.4, 0., 12., 1.65),
        ] {
            self.solid(vec3(x, y + s * 0.5, z), Vec3::splat(s), tile(5));
        }
    }

    fn rail(&mut self, p: Vec3, dir: Vec3, len: f32) {
        let size = dir.abs() * len;
        let center = p + dir * (len * 0.5);
        let count = (len / 2.).ceil() as usize;
        self.solids.push(Aabb {
            min: center - size * 0.5 - vec3(0.09, 0., 0.09),
            max: center + size * 0.5 + vec3(0.09, 1.02, 0.09),
        });
        for i in 0..=count {
            let q = p + dir * (len * i as f32 / count as f32);
            self.block(q + Vec3::Y * 0.53, vec3(0.155, 1.06, 0.155), DARK);
            self.block(q + Vec3::Y * 0.19, vec3(0.23, 0.38, 0.23), STEEL);
            self.block(q + Vec3::Y * 0.88, vec3(0.17, 0.11, 0.17), ICE);
        }
        for (h, m) in [(0.5, DARK), (1.02, RUST)] {
            self.block(center + Vec3::Y * h, size + Vec3::splat(0.082), m);
        }
    }

    fn facades(&mut self) {
        for (x, y, z, width, depth) in [
            (-7., 7.6, 2.5, 7.6, 7.),
            (10., 5.2, 0.5, 8., 5.),
            (-12.5, 10., -2., 2.8, 5.),
            (2.4, 4., -15., 10., 4.),
        ] {
            let base = vec3(x, 0., z - depth / 2.);
            self.solid(
                base + Vec3::Y * (y * 0.5 - 1.5),
                vec3(width, y + 3., depth),
                STEEL,
            );
            for (h, m, t) in [(0.4, DARK, 0.7), (y - 0.32, RUST, 0.5), (y, DARK, 0.26)] {
                self.block(base + Vec3::Y * h, vec3(width + 0.29, t, depth + 0.29), m);
            }
            for side in [-1., 1.] {
                let q = vec3(x + side * (width / 2. - 0.16), y / 2., z);
                self.block(q, vec3(0.42, y, 0.4), DARK);
                self.block(q + vec3(0., 0., 0.21), vec3(0.12, y * 0.67, 0.04), IVORY);
                self.block(q + vec3(0., y * 0.37, 0.21), vec3(0.14, 0.34, 0.05), AMBER);
            }
            self.block(
                base + Vec3::Y * (y + 0.51),
                vec3(width * 0.63, 1.1, depth * 0.65),
                DARK,
            );
            self.panel(
                vec3(x, y + 0.56, z - depth * 0.175 + 0.01),
                Vec3::X * width * 0.24,
                Vec3::Y * 0.32,
                tile(3),
            );
            self.panel(
                vec3(x, 1.42, z + 0.01),
                Vec3::X * width * 0.38,
                Vec3::Y * 0.7,
                tile(3),
            );
        }
        self.block(vec3(-6.6, 4.52, 2.57), vec3(5.18, 5., 0.18), DARK);
        self.panel(
            vec3(-6.6, 4.52, 2.67),
            Vec3::X * 2.45,
            Vec3::Y * 2.37,
            Material {
                glow: 0.52,
                ..tile(6)
            },
        );
        self.panel(
            vec3(-6.6, 1.96, 2.65),
            Vec3::X * 2.57,
            Vec3::Y * 0.12,
            tile(4),
        );
        for x in [-9.66, -3.85] {
            self.block(vec3(x, 4.55, 2.66), vec3(0.09, 4.74, 0.15), ICE);
        }
        self.panel(
            vec3(9.8, 2.18, 0.53),
            Vec3::X * 2.55,
            Vec3::Y * 2.18,
            tile(9),
        );
        self.panel(vec3(9.8, 4.2, 0.57), Vec3::X * 2.55, Vec3::Y * 0.2, tile(4));
        for i in 0..3 {
            self.block(
                vec3(8. + i as f32 * 1.8, 4.65, 0.69),
                vec3(1.46, 0.09, 0.2),
                ICE,
            );
        }
        for (x, h, z) in [(8., 6., -2.), (-8., 8., 0.), (1., 4., -16.), (13., 4., -1.)] {
            self.antenna(vec3(x, h, z), 1.);
        }
        self.block(vec3(24., -6., -10.), vec3(3.2, 30., 4.), DARK);
        self.antenna(vec3(24., 9., -10.), 1.);
        // Sagging power lines.
        for offset in [0., 0.36] {
            let point = |t: f32| {
                vec3(
                    8. + 16. * t,
                    9. + 3. * t - (3. + offset) * (4. * t * (1. - t)),
                    -2. - 8. * t,
                )
            };
            for i in 0..12 {
                self.beam(
                    point(i as f32 / 12.),
                    point((i + 1) as f32 / 12.),
                    0.042,
                    DARK,
                );
            }
        }
    }

    fn antenna(&mut self, p: Vec3, s: f32) {
        for (h, r, m) in [(1.2, 0.39, DARK), (2.3, 0.18, IVORY), (4., 0.058, DARK)] {
            self.block(p + Vec3::Y * (h * s / 2.), vec3(r, h, r) * s, m);
        }
        self.block(p + Vec3::Y * (3. * s), vec3(1.13, 0.08, 0.08) * s, DARK);
        self.block(
            p + Vec3::Y * (4. * s),
            vec3(0.12, 0.22, 0.12) * s,
            light(vec3(1.4, 0.19, 0.04)),
        );
    }

    fn gate(&mut self) {
        for side in [-1., 1.] {
            let x = side * 2.95;
            self.solid(vec3(x, 2.25, -4.), vec3(1.36, 4.5, 2.), DARK);
            self.block(vec3(x, 2.35, -3.), vec3(1., 4.2, 0.16), IVORY);
            self.panel(
                vec3(x, 1.53, -2.89),
                Vec3::X * 0.42,
                Vec3::Y * 0.52,
                tile(8),
            );
            self.block(vec3(side * 2.25, 2., -3.1), vec3(0.1, 4., 0.2), ICE);
            self.beam(
                vec3(side * 2.35, 2.85, -3.2),
                vec3(side * 1.22, 4.15, -3.2),
                0.18,
                DARK,
            );
        }
        self.solid(vec3(0., 4.36, -4.), vec3(7.52, 1., 2.4), RUST);
        self.block(vec3(0., 4.39, -2.78), vec3(4., 0.78, 0.14), DARK);
        self.block(vec3(0., 4.39, -2.7), vec3(3.43, 0.18, 0.04), ICE);
        self.block(vec3(0., 4.94, -4.), vec3(7.76, 0.22, 2.66), DARK);
    }

    fn shard(&mut self, id: usize, p: Vec3) {
        for (size, y, m) in [(1.62, 0.06, DARK), (1.42, 0.13, ICE), (1.22, 0.17, DARK)] {
            self.block(p + Vec3::Y * (y - 1.4), vec3(size, 0.09, size), m);
        }
        let ring = [Vec3::X, Vec3::Z, -Vec3::X, -Vec3::Z];
        for i in 0..4 {
            for side in [-1., 1.] {
                let a = ring[i] * 0.4;
                let b = ring[(i + 1) % 4] * 0.4;
                let tip = Vec3::Y * 0.72 * side;
                let c = vec3(0.06, 0.92, 1.25) * (0.56 + 0.16 * i as f32 + 0.15 * side);
                for (offset, lit) in [(a, false), (b, true), (tip, side > 0.)] {
                    let color = if lit { c + vec3(0.49, 0.28, 0.1) } else { c };
                    self.vertices.push(Vertex {
                        light_uv: [0.5; 2],
                        pos: offset.to_array(),
                        uv: [0., 0.],
                        color: color.to_array(),
                        surface: [0., 1., id as f32],
                    });
                }
            }
        }
    }

    fn skyline(&mut self) {
        let mut seed = 42u32;
        let mut rand = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16777216.
        };
        for i in 0..90 {
            let a = i as f32 * 2.4;
            let p = vec3(a.cos(), 0., a.sin()) * (35. + rand() * 68.);
            let height = rand().powi(2) * 24. + 3.;
            let w = 3. + rand() * 8.;
            self.block(
                p + Vec3::Y * (height * 0.5 - 18.),
                vec3(w, height + 36., w),
                DARK,
            );
            if i % 2 == 0 {
                self.block(p + Vec3::Y * height, vec3(w * 0.65, 3., w * 0.67), STEEL);
                self.antenna(p + Vec3::Y * height, 1. + rand());
            }
            for j in 0..4 {
                self.block(
                    p + vec3(0., height - 1. - 1.35 * j as f32, 0.),
                    vec3(w + 0.05, 0.22, w + 0.05),
                    if i % 3 == 0 { AMBER } else { STEEL },
                );
            }
        }
    }
}
