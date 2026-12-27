use crate::{demo::SHARDS, scene::Scene};
use glam::{Mat4, Vec3, vec3};
use sector42_physics::{Aabb, Player};

pub struct Simulation {
    player: Player,
    spawn: Vec3,
    start_yaw: f32,
    yaw: f32,
    pitch: f32,
    solids: Vec<Aabb>,
    fly: bool,
    pub mask: u8,
}

impl Simulation {
    pub fn new(scene: Scene) -> Self {
        Self {
            player: Player::new(scene.spawn),
            spawn: scene.spawn,
            start_yaw: scene.yaw,
            yaw: scene.yaw,
            pitch: if scene.fly { 0. } else { 0.065 },
            solids: scene.solids,
            fly: scene.fly,
            mask: 0,
        }
    }
    pub fn restart(&mut self) {
        self.player = Player::new(self.spawn);
        self.yaw = self.start_yaw;
        self.pitch = if self.fly { 0. } else { 0.065 };
        self.mask = 0;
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
    pub fn update(&mut self, dt: f32, keys: u32) {
        let key = |bit: u32| ((keys >> bit) & 1) as f32;
        let (s, c) = self.yaw.sin_cos();
        let stride = key(0) - key(1);
        let side = key(3) - key(2);
        let right = vec3(c, 0., s);
        let sprint = key(4) > 0.;
        let jump = key(5) > 0.;
        if self.fly {
            let motion = self.direction() * stride + right * side + Vec3::Y * (key(5) - key(6));
            self.player.feet += motion.clamp_length_max(1.) * dt * if sprint { 20. } else { 7. };
            return;
        }
        self.player.update(
            dt,
            vec3(s, 0., -c) * stride + right * side,
            sprint,
            jump,
            &self.solids,
        );
        if self.player.feet.y < -7. {
            self.player = Player::new(self.spawn);
            self.yaw = self.start_yaw;
            self.pitch = 0.;
        }
        for (i, p) in SHARDS.iter().enumerate() {
            if (self.player.feet + Vec3::Y).distance(*p) < 1.17 {
                self.mask |= 1 << i;
            }
        }
    }

    pub fn camera(&self, aspect: f32, time: f32) -> [[f32; 4]; 13] {
        let eye = self.player.eye();
        let vp = Mat4::perspective_rh(1.13, aspect, 0.04, 512.)
            * Mat4::look_to_rh(eye, self.direction(), Vec3::Y);
        let mut data = [[0.; 4]; 13];
        data[..4].copy_from_slice(&vp.to_cols_array_2d());
        data[4..8].copy_from_slice(&vp.inverse().to_cols_array_2d());
        data[8] = eye.extend(time).to_array();
        for (i, p) in SHARDS.iter().enumerate() {
            data[9 + i] = p
                .extend(u8::from(self.mask & (1 << i) == 0) as f32)
                .to_array();
        }
        data[12][0] = u8::from(self.fly) as f32;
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
        assert!(Scene::from_quake(b"broken").is_err());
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
