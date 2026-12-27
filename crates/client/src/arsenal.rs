//! Sector42 arena rules. Distances are in metres, times in seconds.
use crate::combat::Arena;
use glam::Vec3;

// Slots 1–9 match the arena hotkeys and inventory mask. Zero is the demo gun.
#[repr(u8)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Weapon {
    #[default]
    Pulse,
    Gauntlet,
    Machine,
    Shotgun,
    Grenade,
    Rocket,
    Lightning,
    Rail,
    Plasma,
    Bfg,
}
use Weapon::*;

impl Weapon {
    pub fn from_id(id: &str) -> Self {
        match id {
            "gauntlet" => Gauntlet,
            "machinegun" => Machine,
            "shotgun" => Shotgun,
            "grenadel" => Grenade,
            "rocketl" => Rocket,
            "lightning" => Lightning,
            "railgun" => Rail,
            "plasma" => Plasma,
            "bfg" => Bfg,
            _ => Pulse,
        }
    }
    fn delay(self) -> f32 {
        match self {
            Pulse => 0.19,
            Gauntlet => 0.4,
            Machine | Plasma => 0.1,
            Shotgun => 1.,
            Rocket => 0.8,
            Grenade => 0.85,
            Lightning => 0.05,
            Rail => 1.5,
            Bfg => 0.25,
        }
    }
}

struct Missile {
    pos: Vec3,
    velocity: Vec3,
    kind: Weapon,
    age: f32,
}
#[derive(Default)]
pub struct Arsenal {
    pub weapon: Weapon,
    missiles: Vec<Missile>,
    cooldown: f32,
    pub haste: bool,
    pub flash: f32,
    pub shot: bool,
    impact: Option<(Vec3, f32)>,
}
const BODY: [(f32, f32, u8); 4] = [
    (0., 0.28, 50),
    (-0.49, 0.44, 34),
    (-1.04, 0.37, 26),
    (-1.39, 0.31, 26),
];

// Test the swept segment, including the radius at its far end. Never
// accept a hit through the first solid along the path.
fn hit(start: Vec3, dir: Vec3, length: f32, bot: Vec3) -> Option<(f32, u8)> {
    BODY.iter()
        .filter_map(|&(height, radius, damage)| {
            let delta = bot + Vec3::Y * height - start;
            let t = delta.dot(dir);
            let d2 = radius * radius - (delta - dir * t).length_squared();
            if d2 < 0. || t < 0. {
                return None;
            }
            let entry = (t - d2.sqrt()).max(0.);
            (entry < length).then_some((entry, damage))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

impl Arsenal {
    pub fn reset(&mut self) {
        *self = Self {
            weapon: self.weapon,
            ..Self::default()
        };
    }

    pub fn projectiles(&self) -> bool {
        !self.missiles.is_empty() || self.impact.is_some()
    }

    pub fn camera(&self, out: &mut [[f32; 4]]) {
        for (slot, m) in out.iter_mut().zip(&self.missiles) {
            let code = match m.kind {
                Plasma => 2.,
                Bfg => 3.,
                _ => 1.,
            };
            *slot = m.pos.extend(code).to_array();
        }
        if let Some((pos, t)) = self.impact {
            out[out.len() - 1] = pos.extend(4. + t * 8.).to_array();
        }
    }

    pub fn update(
        &mut self,
        dt: f32,
        arena: &Arena,
        eye: Vec3,
        dir: Vec3,
        bot: Vec3,
        firing: bool,
    ) -> (u8, u8) {
        let mut damage = 0u8;
        let mut recoil = 0u8;
        self.cooldown = (self.cooldown - dt).max(0.);
        self.flash = (self.flash - dt * 9.).max(0.);
        self.impact = self
            .impact
            .and_then(|(p, t)| (t > dt).then_some((p, t - dt)));
        self.shot = firing && self.cooldown <= 0.;
        if self.shot {
            self.flash = 1.;
            self.cooldown = self.weapon.delay() / if self.haste { 1.3 } else { 1. };
            match self.weapon {
                Grenade | Rocket | Plasma | Bfg => {
                    let (speed, lift) = match self.weapon {
                        Grenade => (21., 5.),
                        Rocket => (28., 0.),
                        Plasma => (60., 0.),
                        _ => (48., 0.),
                    };
                    if self.missiles.len() == 7 {
                        self.missiles.remove(0);
                    }
                    self.missiles.push(Missile {
                        pos: eye,
                        velocity: dir * speed + Vec3::Y * lift,
                        kind: self.weapon,
                        age: 0.,
                    });
                }
                gun => {
                    let reach = match gun {
                        Gauntlet => 1.3,
                        Lightning => 24.,
                        _ => 100.,
                    };
                    let right = dir.cross(Vec3::Y).normalize_or_zero();
                    let up = right.cross(dir);
                    let count = if gun == Shotgun { 11 } else { 1 };
                    for i in 0..count {
                        let angle = i as f32 * 2.4;
                        let ray = (dir
                            + (right * angle.cos() + up * angle.sin()) * 0.024 * (i as f32).sqrt())
                        .normalize_or_zero();
                        let limit = arena.cast(eye, eye + ray * reach) * reach;
                        if let Some((_, body)) = hit(eye, ray, limit, bot) {
                            damage = damage.saturating_add(match gun {
                                Gauntlet => 50,
                                Machine => 7,
                                Shotgun => 10,
                                Lightning => 8,
                                Rail => 100,
                                _ => body,
                            });
                        }
                    }
                }
            }
        }
        self.missiles.retain_mut(|m| {
            // Substep arcing rounds so slow frames cannot skip a stair or ledge.
            let steps = (dt * 90.).ceil().max(1.) as u32;
            let tick = dt / steps as f32;
            for _ in 0..steps {
                m.age += tick;
                if m.kind == Grenade {
                    m.velocity.y -= arena.hulls.map_or(25., |h| h.gravity() / 32.) * tick;
                }
                let travel = m.velocity * tick;
                let ray = travel.normalize_or_zero();
                let wall = arena.cast(m.pos, m.pos + travel);
                let length = travel.length() * wall;
                let contact = hit(m.pos, ray, length, bot);
                m.pos += ray * contact.map_or(length, |c| c.0);
                if wall < 1. || contact.is_some() || m.age > 3. {
                    let center = m.pos - ray * 0.045;
                    let (direct, radius) = match m.kind {
                        Plasma => (20, 0.8),
                        Bfg => (100, 4.),
                        _ => (100, 3.8),
                    };
                    let splash = |target: Vec3| {
                        if arena.cast(center, target) < 1. {
                            return 0;
                        }
                        (direct as f32 * (1. - center.distance(target) / radius).max(0.)) as u8
                    };
                    damage = damage.saturating_add(if contact.is_some() {
                        direct
                    } else {
                        splash(bot - Vec3::Y * 0.6)
                    });
                    recoil = recoil.saturating_add(splash(eye - Vec3::Y * 0.6) / 2);
                    self.impact = Some((center, 0.14));
                    return false;
                }
            }
            true
        });
        (damage, recoil)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weapons_have_different_reach_and_travel_times() {
        let arena = Arena {
            boxes: &[],
            hulls: None,
            markers: &[],
        };
        let fire = |a: &mut Arsenal, f| {
            a.update(0.05, &arena, Vec3::ZERO, Vec3::X, Vec3::X * 7., f)
                .0
        };
        for (weapon, expected) in [(Machine, 7), (Gauntlet, 0), (Rail, 100), (Lightning, 8)] {
            let mut a = Arsenal {
                weapon,
                ..Default::default()
            };
            assert_eq!(fire(&mut a, true), expected);
        }
        let mut rocket = Arsenal {
            weapon: Rocket,
            ..Default::default()
        };
        assert_eq!(fire(&mut rocket, true), 0);
        assert_eq!((0..6).map(|_| fire(&mut rocket, false)).sum::<u8>(), 100);
    }
}
