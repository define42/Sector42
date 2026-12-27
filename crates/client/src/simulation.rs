use crate::{
    combat::{Arena, Hunt},
    demo::SHARDS,
    duel::Duel,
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
    fall_limit: f32,
    start_yaw: f32,
    yaw: f32,
    pitch: f32,
    solids: Vec<Aabb>,
    imported: bool,
    pub ibsp: bool,
    arena_mode: bool,
    navigation: Option<std::rc::Rc<crate::aas::Navigation>>,
    pub pad_launch: bool,
    pub duel: Option<Duel>,
    pub difficulty: u8,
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
        // Space arenas may have only sky below their walkable platforms.
        let fall_limit = if scene.imported {
            scene
                .vertices
                .iter()
                .filter(|v| v.surface[2] == 0.)
                .fold(arena_start.y, |y, v| y.min(v.pos[1]))
                - 3.
        } else {
            -7. + 1.65
        };
        let mut sim = Self {
            arena_start,
            fall_limit,
            player: Player::new(scene.spawn),
            walker: Walker::new(scene.spawn),
            spawn: scene.spawn,
            start_yaw: scene.yaw,
            yaw: scene.yaw,
            pitch: 0.,
            solids: scene.solids,
            imported: scene.imported,
            ibsp: scene.ibsp,
            arena_mode: false,
            navigation: None,
            pad_launch: false,
            duel: (scene.ibsp && scene.hulls.is_some()).then(|| Duel::new(3)),
            difficulty: 3,
            hunting: scene.hulls.is_some(),
            hulls: scene.hulls,
            markers: scene.markers,
            hunt: Hunt::new(),
            mask: 0,
        };
        sim.restart();
        sim
    }
    pub fn enable_arena(&mut self, aas: &[u8]) -> Result<(), String> {
        if !self.ibsp {
            return Err("Expected OpenArena geometry".into());
        }
        self.arena_mode = true;
        self.navigation = None;
        if !aas.is_empty() {
            self.navigation = Some(std::rc::Rc::new(crate::aas::Navigation::parse(aas)?));
        }
        Ok(())
    }
    pub fn restart(&mut self) {
        self.pad_launch = false;
        self.respawn();
        if !self.imported && !self.hunting {
            self.pitch = 0.065;
        }
        if self.duel.is_some() {
            let mut duel = Duel::new(self.difficulty);
            if self.arena_mode
                && let Some(hulls) = &self.hulls
            {
                duel.enable_arena(hulls, self.navigation.clone());
            }
            self.duel = Some(duel);
        }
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
        if let Some(duel) = &self.duel {
            duel.bearing(self.eye(), self.yaw)
        } else {
            self.hunt.bearing(self.eye(), self.yaw)
        }
    }
    pub fn update(&mut self, dt: f32, keys: u32) {
        self.pad_launch = false;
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
            self.walker.haste = self.duel.as_ref().is_some_and(|d| d.inventory.haste > 0.);
            self.walker.update(dt, wish, sprint, jump, hulls);
            self.pad_launch = self.walker.take_pad_launch();
        } else {
            self.player.update(dt, wish, sprint, jump, &self.solids);
        }
        if self.eye().y < self.fall_limit {
            if let Some(duel) = &mut self.duel {
                duel.fall();
            }
            self.respawn();
            return;
        }
        if self.hunting {
            let arena = Arena {
                hulls: self.hulls.as_ref(),
                boxes: &self.solids,
                markers: &self.markers,
            };
            let (eye, dir) = (self.eye(), self.direction());
            if let Some(duel) = &mut self.duel {
                if duel.update(dt, &arena, eye, dir, key(7) > 0.) {
                    self.respawn();
                }
            } else {
                self.hunt.update(dt, &arena, eye, dir, key(7) > 0.);
            }
        } else {
            for (i, p) in SHARDS.iter().enumerate() {
                if (self.player.feet + Vec3::Y).distance(*p) < 1.17 {
                    self.mask |= 1 << i;
                }
            }
        }
    }

    fn respawn(&mut self) {
        self.walker = Walker::new(self.arena_start);
        self.player = Player::new(self.spawn);
        self.yaw = self.start_yaw;
        self.pitch = 0.;
    }

    pub fn camera(&self, aspect: f32, time: f32) -> [[f32; 4]; 21] {
        let eye = self.eye();
        let vp = Mat4::perspective_rh(1.13, aspect, 0.04, 512.)
            * Mat4::look_to_rh(eye, self.direction(), Vec3::Y);
        let mut data = [[0.; 4]; 21];
        data[..4].copy_from_slice(&vp.to_cols_array_2d());
        data[4..8].copy_from_slice(&vp.inverse().to_cols_array_2d());
        data[8] = eye.extend(time).to_array();
        if let Some(duel) = &self.duel {
            duel.camera(&mut data);
        } else if self.hunting {
            self.hunt.camera(&mut data);
        } else {
            for (i, p) in SHARDS.iter().enumerate() {
                data[9 + i] = p
                    .extend(u8::from(self.mask & (1 << i) == 0) as f32)
                    .to_array();
            }
        }
        data[12][0] = if self.ibsp {
            2.
        } else {
            u8::from(self.imported) as f32
        };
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

// Exercise spawn selection and combat without bundling any game assets.
#[test]
#[ignore = "set SECTOR42_ARENAS to a folder containing unpacked IBSP46 maps"]
fn local_duel() {
    fn play(path: &std::path::Path) -> Result<f32, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let map = sector42_bsp::ibsp::load(&bytes)?;
        // Collision and simulation need no external image files.
        let layers = map.materials.len().min(crate::scene::MAX_LAYERS);
        let scene = Scene::from_ibsp(map, vec![0; layers * crate::scene::LAYER_BYTES])?;
        let mut sim = Simulation::new(scene);
        sim.enable_arena(&std::fs::read(path.with_extension("aas")).unwrap_or_default())?;
        const DT: f32 = 1. / 60.;
        let mut seconds = 0.;
        for fire in [true, false] {
            sim.restart();
            for tick in 1..=90 * 60 {
                if fire {
                    let frame = sim.camera(1., tick as f32 * DT);
                    if frame[9][3] != 0. {
                        let v = Vec3::from_slice(&frame[9]) - sim.eye();
                        sim.yaw = v.x.atan2(-v.z);
                        sim.pitch = v.y.atan2(v.with_y(0.).length()).clamp(-1.54, 1.54);
                    }
                }
                // Do not waste finite ammunition firing into a wall.
                let exposed = fire
                    && sim
                        .duel
                        .as_ref()
                        .is_some_and(|d| d.visible_to(sim.eye(), sim.hulls.as_ref().unwrap()));
                sim.update(DT, if exposed { 128 } else { 0 });
                if sim.duel.as_ref().is_some_and(Duel::complete) {
                    seconds += tick as f32 * DT;
                    break;
                }
            }
            let duel = sim.duel.as_ref().ok_or("Arena did not start a duel")?;
            if !duel.complete() || (duel.points == crate::duel::LIMIT) != fire {
                return Err(format!(
                    "fire={fire} score {}–{} at {:?}",
                    duel.points, duel.rival_points, sim.arena_start
                ));
            }
        }
        Ok(seconds)
    }

    let dir = std::env::var("SECTOR42_ARENAS").unwrap();
    let mut total = 0;
    let mut failures = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("bsp"))
        {
            continue;
        }
        total += 1;
        match play(&path) {
            Ok(seconds) => eprintln!("{path:?} finished both matches in {seconds:.2}s"),
            Err(reason) => failures.push(format!("{path:?} {reason}")),
        }
    }
    assert!(total > 0, "No arena BSPs found");
    assert!(
        failures.is_empty(),
        "{} of {total} arenas failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
    eprintln!("Verified wins and losses on all {total} arenas");
}

#[test]
#[ignore = "set SECTOR42_ARENAS to a folder containing the unpacked arenas"]
fn local_interactions() {
    use crate::arsenal::Weapon;
    let dir = std::path::PathBuf::from(std::env::var("SECTOR42_ARENAS").unwrap());
    let load = |name: &str| {
        let path = dir.join(format!("{name}.bsp"));
        let map = sector42_bsp::ibsp::load(&std::fs::read(&path).unwrap()).unwrap();
        let layers = map.materials.len();
        let scene = Scene::from_ibsp(map, vec![0; layers * crate::scene::LAYER_BYTES]).unwrap();
        let mut sim = Simulation::new(scene);
        sim.enable_arena(&std::fs::read(path.with_extension("aas")).unwrap_or_default())
            .unwrap();
        sim.restart();
        sim
    };

    const LEFT: u32 = 4;
    for hz in [30, 60, 120] {
        let dt = 1. / hz as f32;
        let mut sim = load("oa_spirit3");
        let floor = sim.eye().y;
        let mut launches = 0;
        for _ in 0..hz {
            sim.update(dt, if launches == 0 { LEFT } else { 0 });
            launches += u32::from(sim.pad_launch);
        }
        assert_eq!(launches, 1);
        assert!(sim.eye().y > floor + 1.);

        let mut sim = load("am_galmevish");
        assert!(!sim.duel.as_ref().unwrap().inventory.owns(Weapon::Shotgun));
        for _ in 0..2 * hz {
            sim.update(dt, LEFT);
            if sim.duel.as_ref().unwrap().pickup == Some("shotgun") {
                break;
            }
        }
        let d = sim.duel.as_mut().unwrap();
        d.equip("shotgun");
        assert!(d.arsenal.weapon == Weapon::Shotgun);
        assert_eq!(d.inventory.ammo[Weapon::Shotgun as usize], 10);
        sim.update(dt, 128);
        assert_eq!(
            sim.duel.as_ref().unwrap().inventory.ammo[Weapon::Shotgun as usize],
            9
        );
    }
}
