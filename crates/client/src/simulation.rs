use crate::{
    combat::{Arena, Hunt},
    demo::SHARDS,
    scene::Scene,
    walk::Walker,
};
use glam::{Mat4, Vec3, vec3};
use sector42_physics::{Aabb, Player};

pub struct Simulation {
    player: Player,
    walker: Walker,
    spawn: Vec3,
    arena_start: Vec3,
    start_yaw: f32,
    yaw: f32,
    pitch: f32,
    solids: Vec<Aabb>,
    imported: bool,
    hulls: Option<sector42_bsp::Hulls>,
    markers: Vec<Vec3>,
    pub hunting: bool,
    pub hunt: Hunt,
    pub mask: u8,
}

impl Simulation {
    pub fn new(scene: Scene) -> Self {
        let arena_start = scene.hulls.as_ref().map_or(scene.spawn, |h| {
            crate::walk::arena_start(scene.spawn, &scene.markers, h)
        });
        let mut sim = Self {
            arena_start,
            player: Player::new(scene.spawn),
            walker: Walker::new(scene.spawn),
            spawn: scene.spawn,
            start_yaw: scene.yaw,
            yaw: scene.yaw,
            pitch: 0.,
            solids: scene.solids,
            imported: scene.imported,
            hunting: scene.hulls.is_some(),
            hulls: scene.hulls,
            markers: scene.markers,
            hunt: Hunt::new(),
            mask: 0,
        };
        sim.restart();
        sim
    }
    pub fn restart(&mut self) {
        self.player = Player::new(self.spawn);
        self.walker = Walker::new(self.arena_start);
        self.yaw = self.start_yaw;
        self.pitch = if self.imported || self.hunting {
            0.
        } else {
            0.065
        };
        self.mask = 0;
        self.hunt = Hunt::new();
    }
    pub fn can_hunt(&self) -> bool {
        !self.imported || self.hulls.is_some()
    }
    pub fn look(&mut self, dx: f32, dy: f32) {
        self.yaw += dx * 0.0025;
        self.pitch = (self.pitch - dy * 0.0025).clamp(-1.54, 1.54);
    }
    fn direction(&self) -> Vec3 {
        let (s, c) = self.yaw.sin_cos();
        vec3(
            s * self.pitch.cos(),
            self.pitch.sin(),
            -c * self.pitch.cos(),
        )
    }
    fn eye(&self) -> Vec3 {
        if self.imported && self.hunting {
            self.walker.eye()
        } else if self.imported {
            self.player.feet + Vec3::Y * (22. / 32.)
        } else {
            self.player.eye()
        }
    }
    pub fn bearing(&self) -> f32 {
        self.hunt.bearing(self.eye(), self.yaw)
    }
    pub fn update(&mut self, dt: f32, keys: u32) {
        let key = |bit: u32| ((keys >> bit) & 1) as f32;
        let (s, c) = self.yaw.sin_cos();
        let stride = key(0) - key(1);
        let side = key(3) - key(2);
        let right = vec3(c, 0., s);
        let sprint = key(4) > 0.;
        let jump = key(5) > 0.;
        let wish = vec3(s, 0., -c) * stride + right * side;
        if self.imported && !self.hunting {
            let motion = self.direction() * stride + right * side + Vec3::Y * (key(5) - key(6));
            self.player.feet += motion.clamp_length_max(1.) * dt * if sprint { 20. } else { 7. };
            return;
        }
        if let Some(hulls) = &self.hulls {
            self.walker.update(dt, wish, sprint, jump, hulls);
        } else {
            self.player.update(dt, wish, sprint, jump, &self.solids);
            if self.player.feet.y < -7. {
                self.player = Player::new(self.spawn);
                self.yaw = self.start_yaw;
                self.pitch = 0.;
            }
        }
        if self.hunting {
            let arena = Arena {
                hulls: self.hulls.as_ref(),
                boxes: &self.solids,
                markers: &self.markers,
            };
            self.hunt
                .update(dt, &arena, self.eye(), self.direction(), key(7) > 0.);
        } else {
            for (i, p) in SHARDS.iter().enumerate() {
                if (self.player.feet + Vec3::Y).distance(*p) < 1.17 {
                    self.mask |= 1 << i;
                }
            }
        }
    }

    pub fn camera(&self, aspect: f32, time: f32) -> [[f32; 4]; 13] {
        let eye = self.eye();
        let vp = Mat4::perspective_rh(1.13, aspect, 0.04, 512.)
            * Mat4::look_to_rh(eye, self.direction(), Vec3::Y);
        let mut data = [[0.; 4]; 13];
        data[..4].copy_from_slice(&vp.to_cols_array_2d());
        data[4..8].copy_from_slice(&vp.inverse().to_cols_array_2d());
        data[8] = eye.extend(time).to_array();
        if self.hunting {
            self.hunt.camera(&mut data);
        } else {
            for (i, p) in SHARDS.iter().enumerate() {
                data[9 + i] = p
                    .extend(u8::from(self.mask & (1 << i) == 0) as f32)
                    .to_array();
            }
        }
        data[12][0] = u8::from(self.imported) as f32;
        data
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::station;

    #[test]
    fn walk_the_course() {
        let scene = station();
        assert_eq!(scene.name, "Relay Station");
        assert_eq!(scene.vertices.len() % 3, 0);
        assert!(scene.vertices.iter().all(|v| Vec3::from(v.pos).is_finite()));
        assert!(!scene.pixels.is_empty());
        let mut sim = Simulation::new(scene);
        assert_eq!(sim.mask, 0);
        for (key, ticks, mask) in [(1, 288, 1), (4, 120, 3), (8, 252, 7)] {
            for _ in 0..ticks {
                sim.update(1. / 60., key);
            }
            assert_eq!(sim.mask, mask);
        }
        sim.restart();
        sim.look(0., -2000.);
        assert_eq!(sim.mask, 0);
        assert!(sim.camera(1.5, 2.).iter().flatten().all(|f| f.is_finite()));
    }

    #[test]
    fn bad_level_is_rejected() {
        assert!(sector42_bsp::maps(b"broken").is_err());
    }

    #[test]
    fn validate_shaders() {
        let shader = naga::front::wgsl::parse_str(include_str!("world.wgsl")).unwrap();
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&shader)
        .unwrap();
    }
}

// Optional end-to-end check on locally installed maps. No assets in the tree.
#[test]
#[ignore = "set SECTOR42_MAPS to a folder containing unpacked BSPs"]
fn local_map_walkthrough() {
    let dir = std::env::var("SECTOR42_MAPS").unwrap();
    let mut total = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("bsp") {
            continue;
        }
        let data = std::fs::read(&path).unwrap();
        let scene = Scene::from_quake(sector42_bsp::load(&data).unwrap()).unwrap();
        let mut sim = Simulation::new(scene);
        assert!(sim.hunting);
        for key in [1, 2, 4, 8] {
            sim.restart();
            for _ in 0..180 {
                sim.update(1. / 60., key);
                let body = crate::walk::raw(sim.eye() - Vec3::Y * (22. / 32.));
                assert_ne!(
                    sim.hulls.as_ref().unwrap().contents(true, body),
                    -2,
                    "{path:?}"
                );
            }
        }
        // Aim at the first exposed drone. Repeat until the round ends.
        sim.restart();
        for _ in 0..1800 {
            let frame = sim.camera(1., 0.);
            let mut keys = 0;
            for d in &frame[9..12] {
                let p = Vec3::from_slice(d);
                let origin = crate::walk::raw(sim.eye());
                if d[3] == 0.
                    || sim
                        .hulls
                        .as_ref()
                        .unwrap()
                        .trace(false, origin, crate::walk::raw(p))
                        .fraction
                        < 1.
                {
                    continue;
                }
                let v = (p - sim.eye()).normalize_or_zero();
                sim.yaw = v.x.atan2(-v.z);
                sim.pitch = v.y.asin();
                keys = 128;
                break;
            }
            sim.update(1. / 30., keys);
            if sim.hunt.complete() {
                break;
            }
        }
        assert_eq!(sim.hunt.kills, 9, "{path:?}, spawn {:?}", sim.arena_start);
        total += 1;
    }
    assert!(total > 0);
    eprintln!("Verified movement and completed Drone Hunt on {total} maps");
}
