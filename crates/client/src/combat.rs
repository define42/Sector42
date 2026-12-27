//! Drone Hunt. Use the same line-of-sight queries for shots and enemy attacks.
use crate::walk::raw;
use glam::{Vec3, vec3};
use sector42_bsp::Hulls;
use sector42_physics::Aabb;

pub const TARGET: u8 = 9;
const RADIUS: f32 = 0.53;
const RELOAD: f32 = 0.19;

pub struct Arena<'a> {
    pub hulls: Option<&'a Hulls>,
    pub boxes: &'a [Aabb],
    pub markers: &'a [Vec3],
}

impl Arena<'_> {
    // Fraction of the segment that is unobstructed.
    pub(crate) fn cast(&self, a: Vec3, b: Vec3) -> f32 {
        if let Some(h) = self.hulls {
            let tr = h.trace(false, raw(a), raw(b));
            return if tr.start_solid { 0. } else { tr.fraction };
        }
        let delta = b - a;
        let mut closest: f32 = 1.;
        for wall in self.boxes {
            let mut near: f32 = 0.;
            let mut far = closest;
            for k in 0..3 {
                if delta[k].abs() < 1e-6 {
                    if a[k] < wall.min[k] || a[k] > wall.max[k] {
                        far = -1.;
                        break;
                    }
                } else {
                    let t = (wall.min[k] - a[k]) / delta[k];
                    let u = (wall.max[k] - a[k]) / delta[k];
                    near = near.max(t.min(u));
                    far = far.min(t.max(u));
                }
            }
            if near <= far {
                closest = near;
            }
        }
        closest
    }
}

#[derive(Default, Clone, Copy)]
struct Drone {
    pos: Vec3,
    hp: u8,
    attack: f32,
    hidden: f32,
    flash: f32,
}

pub const SHOT: u8 = 1;
pub const HIT: u8 = 2;
pub const KILL: u8 = 4;
pub const HURT: u8 = 8;
pub const WAVE: u8 = 16;

pub struct Hunt {
    drones: [Drone; 3],
    pub health: u8,
    pub kills: u8,
    pub events: u8,
    cooldown: f32,
    next_wave: f32,
    time: f32,
    hazard: f32,
}

impl Hunt {
    pub fn new() -> Self {
        Self {
            drones: [Drone::default(); 3],
            health: 100,
            kills: 0,
            events: 0,
            cooldown: 0.,
            next_wave: 0.,
            time: 0.,
            hazard: 0.,
        }
    }

    pub fn complete(&self) -> bool {
        self.health == 0 || self.kills == TARGET
    }

    // Prefer a line of sight ahead of the player. Fan out in cramped spaces,
    // then try a few actual entity locations if the corridors turn sharply.
    fn deploy(&mut self, i: usize, arena: &Arena, eye: Vec3, dir: Vec3) {
        let fwd = dir.with_y(0.).normalize_or_zero();
        let right = fwd.cross(Vec3::Y);
        let mut best = eye;
        let mut best_score = f32::NEG_INFINITY;
        for j in 0..32 {
            let candidate = if j < 24 {
                let theta = [0., -0.64, 0.64][i] + (j as f32 * 2.4);
                let heading = fwd * theta.cos() + right * theta.sin();
                eye + heading * (8. + (i as f32 * 1.6)) + Vec3::Y * if j % 2 == 0 { 0. } else { 1. }
            } else if let Some(marker) = arena.markers.get(j - 24) {
                *marker + Vec3::Y * 0.75
            } else {
                break;
            };
            let delta = candidate - eye;
            let d = delta.length();
            if !(1.5..=15.).contains(&d) {
                continue;
            }
            let space = (arena.cast(eye, candidate) * d - 0.65).max(0.1);
            let p = eye + delta * space / d;
            let separation = self
                .drones
                .iter()
                .enumerate()
                .filter(|(k, other)| *k != i && other.hp > 0)
                .map(|(_, other)| other.pos.distance(p))
                .fold(3., f32::min);
            let score = space.min(7.) + separation * 1.5 + dir.dot(delta / d) * 3.;
            if score > best_score {
                best_score = score;
                best = p;
            }
            if j == 0 && space > 5. && separation > 2. {
                break;
            }
        }
        self.drones[i] = Drone {
            pos: best,
            hp: 3,
            attack: 3.3 + i as f32 * 0.74,
            hidden: 0.,
            flash: 0.,
        };
    }

    fn fire(&mut self, arena: &Arena, eye: Vec3, dir: Vec3) {
        self.events |= SHOT;
        self.cooldown = RELOAD;
        let mut nearest = arena.cast(eye, eye + dir * 80.) * 80.;
        let mut target = None;
        for (i, d) in self.drones.iter().enumerate() {
            if d.hp == 0 {
                continue;
            }
            let v = d.pos - eye;
            let along = v.dot(dir);
            let r2 = v.length_squared() - along * along;
            if along > 0. && r2 < RADIUS * RADIUS && along < nearest {
                nearest = along;
                target = Some(i);
            }
        }
        if let Some(i) = target {
            let drone = &mut self.drones[i];
            drone.hp -= 1;
            drone.flash = 0.11;
            self.events |= HIT;
            if drone.hp == 0 {
                self.kills += 1;
                self.events |= KILL;
                if self.kills.is_multiple_of(3) {
                    self.next_wave = 1.35;
                }
            }
        }
    }

    pub fn update(&mut self, dt: f32, arena: &Arena, eye: Vec3, dir: Vec3, firing: bool) {
        self.events = 0;
        if self.complete() {
            return;
        }
        self.time += dt;
        self.cooldown = (self.cooldown - dt).max(0.);
        if let Some(h) = arena.hulls {
            self.hazard = (self.hazard - dt).max(0.);
            if matches!(h.contents(false, raw(eye - Vec3::Y * 1.2)), -5 | -4) && self.hazard == 0. {
                self.health = self.health.saturating_sub(12);
                self.hazard = 0.5;
                self.events |= HURT;
                if self.health == 0 {
                    return;
                }
            }
        }
        if self.drones.iter().all(|d| d.hp == 0) {
            self.next_wave -= dt;
            if self.next_wave > 0. {
                return;
            }
            for i in 0..3 {
                self.deploy(i, arena, eye, dir);
            }
            self.events |= WAVE;
        }
        if firing && self.cooldown == 0. {
            self.fire(arena, eye, dir);
        }
        let wave = self.kills / 3;
        for i in 0..3 {
            let d = &mut self.drones[i];
            if d.hp == 0 {
                continue;
            }
            d.flash = (d.flash - dt).max(0.);
            let to_eye = eye - d.pos;
            let distance = to_eye.length();
            if distance > 22. || arena.cast(eye, d.pos) < 1. {
                d.hidden += dt;
                if d.hidden > 2.4 {
                    let hp = d.hp;
                    self.deploy(i, arena, eye, dir);
                    self.drones[i].hp = hp;
                }
                continue;
            }
            d.hidden = 0.;
            let axis = to_eye.normalize_or_zero();
            let phase = self.time * 1.5 + i as f32 * 2.1;
            let strafe = axis.cross(Vec3::Y) * phase.sin() * (0.6 + wave as f32 * 0.4);
            let v =
                axis * (distance - 4.8).clamp(-1.6, 1.3) + strafe + Vec3::Y * (0.32 * phase.cos());
            let next = d.pos + v * dt;
            if arena.cast(d.pos, next + v.normalize_or_zero() * 0.45) == 1. {
                d.pos = next;
            }
            d.attack -= dt;
            if d.attack <= 0. {
                self.health = self.health.saturating_sub(7 + wave * 2);
                self.events |= HURT;
                d.attack = 3.0 - wave as f32 * 0.4;
            }
        }
    }

    pub fn camera(&self, data: &mut [[f32; 4]; 21]) {
        for (i, d) in self.drones.iter().enumerate() {
            let state = if d.hp == 0 {
                0.
            } else if d.flash > 0. {
                3.
            } else if d.attack < 0.7 {
                2.
            } else {
                1.
            };
            data[9 + i] = d.pos.extend(state).to_array();
        }
        data[12][2] = 1.;
        data[12][3] = (1. - (RELOAD - self.cooldown) * 8.).max(0.);
    }

    pub fn bearing(&self, eye: Vec3, yaw: f32) -> f32 {
        let mut v = Vec3::ZERO;
        let mut nearest = f32::MAX;
        for d in self.drones {
            let delta = d.pos - eye;
            if d.hp > 0 && delta.length_squared() < nearest {
                nearest = delta.length_squared();
                v = delta;
            }
        }
        if nearest == f32::MAX {
            return f32::NAN;
        }
        v.x.atan2(-v.z) - yaw
    }
}

// Untextured mesh with one instance per uniform slot. The vertex shader
// faces each drone toward the player and switches its eye to warning red.
pub fn meshes(vertices: &mut Vec<crate::scene::Vertex>) {
    use crate::scene::Vertex;
    let armor = vec3(0.24, 0.30, 0.42);
    let orange = vec3(1., 0.38, 0.055);
    let light = vec3(0.85, 0.95, 1.);
    for slot in 1..=13 {
        let mut part = |p: Vec3, size: Vec3, c: Vec3, eye: bool| {
            let h = size * 0.5;
            for n in [Vec3::X, Vec3::Y, Vec3::Z] {
                let u = vec3(n.z, n.x, n.y);
                let v = n.cross(u);
                for sign in [-1., 1.] {
                    let shade = if eye {
                        1.
                    } else {
                        0.68 + 0.32 * sign * n.dot(vec3(-0.49, 1., 0.6))
                    };
                    for (a, b) in [
                        (-1., 1.),
                        (-1., -1.),
                        (1., -1.),
                        (-1., 1.),
                        (1., -1.),
                        (1., 1.),
                    ] {
                        vertices.push(Vertex {
                            light_uv: [0.5; 2],
                            pos: (p + (n * sign + u * a + v * b) * h).to_array(),
                            uv: [0., 0.],
                            color: (c * shade).to_array(),
                            surface: [0., if eye { 1. } else { 0. }, -(slot as f32)],
                        });
                    }
                }
            }
        };
        if slot >= 5 {
            if slot != 5 {
                part(Vec3::ZERO, Vec3::splat(0.18), light, true);
            }
            continue;
        }
        if slot == 4 {
            // The duel bot's origin is the centre of its visor.
            let red = vec3(1., 0.12, 0.07);
            let black = armor * 0.42;
            let white = vec3(0.9, 0.9, 0.84);
            part(vec3(0., -0.58, 0.), vec3(0.54, 0.63, 0.32), black, false);
            part(vec3(0., -0.44, 0.075), vec3(0.6, 0.32, 0.33), red, false);
            part(
                vec3(0., -0.34, 0.255),
                vec3(0.34, 0.065, 0.025),
                light,
                true,
            );
            part(vec3(0., -0.03, 0.), vec3(0.43, 0.43, 0.41), black, false);
            part(vec3(0., 0.12, 0.), vec3(0.51, 0.19, 0.46), red, false);
            part(
                vec3(0., 0., 0.21),
                vec3(0.37, 0.095, 0.047),
                vec3(1., 0.74, 0.23),
                true,
            );
            part(vec3(0., -0.14, 0.2), vec3(0.19, 0.14, 0.085), armor, false);
            part(vec3(0., -0.7, 0.21), vec3(0.5, 0.11, 0.08), white, false);
            for s in [-1., 1.] {
                part(vec3(s * 0.4, -0.43, 0.), vec3(0.24, 0.32, 0.39), red, false);
                part(
                    vec3(s * 0.4, -0.63, 0.06),
                    vec3(0.18, 0.29, 0.26),
                    armor,
                    false,
                );
                part(
                    vec3(s * 0.35, -0.56, 0.29),
                    vec3(0.2, 0.21, 0.36),
                    black,
                    false,
                );
                part(
                    vec3(s * 0.18, -1., 0.),
                    vec3(0.24, 0.42, 0.29),
                    armor,
                    false,
                );
                part(
                    vec3(s * 0.18, -1.30, 0.),
                    vec3(0.23, 0.31, 0.26),
                    black,
                    false,
                );
                part(
                    vec3(s * 0.18, -1.18, 0.14),
                    vec3(0.23, 0.22, 0.1),
                    red,
                    false,
                );
                part(
                    vec3(s * 0.18, -1.48, 0.04),
                    vec3(0.26, 0.17, 0.35),
                    black,
                    false,
                );
            }
            part(
                vec3(-0.2, -0.46, 0.52),
                vec3(0.21, 0.24, 0.65),
                armor,
                false,
            );
            part(
                vec3(-0.2, -0.46, 0.86),
                vec3(0.15, 0.15, 0.08),
                orange,
                true,
            );
            continue;
        }
        part(Vec3::ZERO, vec3(0.72, 0.52, 0.56), armor, false);
        part(vec3(0., 0.26, 0.), vec3(0.55, 0.12, 0.49), orange, false);
        part(
            vec3(0., 0., 0.29),
            vec3(0.54, 0.36, 0.09),
            armor * 0.21,
            false,
        );
        part(
            vec3(0., 0., 0.35),
            vec3(0.34, 0.18, 0.07),
            vec3(1.5, 0.12, 0.03),
            true,
        );
        part(vec3(0., -0.3, 0.), vec3(0.32, 0.12, 0.34), light, true);
        for side in [-1., 1.] {
            part(
                vec3(side * 0.48, 0., 0.),
                vec3(0.27, 0.19, 0.32),
                armor,
                false,
            );
            part(
                vec3(side * 0.54, 0.04, 0.),
                vec3(0.12, 0.58, 0.46),
                orange,
                false,
            );
            part(
                vec3(side * 0.55, 0.04, 0.24),
                vec3(0.07, 0.39, 0.03),
                light,
                true,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn occlusion_and_fire_rate() {
        let wall = Aabb {
            min: vec3(-2., -2., -3.),
            max: vec3(2., 2., -2.),
        };
        let blocked = Arena {
            hulls: None,
            boxes: &[wall],
            markers: &[],
        };
        let clear = Arena {
            hulls: None,
            boxes: &[],
            markers: &[],
        };
        let mut hunt = Hunt::new();
        hunt.drones[0] = Drone {
            hp: 1,
            pos: Vec3::NEG_Z * 6.,
            attack: 3.,
            ..Default::default()
        };
        hunt.update(0.1, &blocked, Vec3::ZERO, Vec3::NEG_Z, true);
        assert_eq!(hunt.events, SHOT);
        hunt.update(0.05, &clear, Vec3::ZERO, Vec3::NEG_Z, true);
        assert_eq!(hunt.kills, 0);
        hunt.update(0.16, &clear, Vec3::ZERO, Vec3::NEG_Z, true);
        assert_eq!(hunt.kills, 1);
        assert_eq!(hunt.events, SHOT | HIT | KILL);
    }
    #[test]
    fn combat_can_be_won_or_lost() {
        let arena = Arena {
            hulls: None,
            boxes: &[],
            markers: &[],
        };
        for attacking in [true, false] {
            let mut hunt = Hunt::new();
            for _ in 0..1800 {
                let aim = hunt
                    .drones
                    .iter()
                    .find(|d| d.hp > 0)
                    .map(|d| d.pos.normalize())
                    .unwrap_or(Vec3::NEG_Z);
                hunt.update(1. / 30., &arena, Vec3::ZERO, aim, attacking);
                if hunt.complete() {
                    break;
                }
            }
            assert!(hunt.complete());
            assert_eq!(hunt.kills == 9, attacking);
            assert_eq!(hunt.health == 0, !attacking);
        }
    }
}
