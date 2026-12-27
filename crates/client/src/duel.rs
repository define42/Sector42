//! Single-player skirmish. The rival shares the player's movement and world
//! collision. A short-range search plans around obstacles without an AAS file.
use crate::{
    combat::{Arena, HIT, HURT, KILL, SHOT},
    walk::{Walker, raw},
};
use glam::{Vec3, vec3};
use sector42_physics::Player;
use std::collections::BTreeSet;

pub const LIMIT: u8 = 5;
pub const LOST_POINT: u8 = 32;
pub const RETURN_FIRE: u8 = 64;
const EYE: f32 = 22. / 32.;

enum Body {
    Map(Walker),
    Station(Player),
}

impl Body {
    fn new(map: bool, eye: Vec3) -> Self {
        if map {
            Self::Map(Walker::new(eye - Vec3::Y * EYE))
        } else {
            Self::Station(Player::new(eye - Vec3::Y * 1.65))
        }
    }
    fn eye(&self) -> Vec3 {
        match self {
            Self::Map(w) => w.eye(),
            Self::Station(p) => p.eye(),
        }
    }
    fn step(&mut self, arena: &Arena, dt: f32, wish: Vec3) {
        match self {
            Self::Map(w) => w.update(dt, wish, false, false, arena.hulls.unwrap()),
            Self::Station(p) => p.update(dt, wish, false, false, arena.boxes),
        }
    }
}

// Navigation points use eye height throughout. Check for both head clearance
// and supporting ground. Never plan a walk across empty air or damaging liquid.
fn floor(arena: &Arena, eye: Vec3, range: f32) -> Option<Vec3> {
    if let Some(h) = arena.hulls {
        let start = eye - Vec3::Y * EYE;
        let end = start - Vec3::Y * range;
        let t = h.trace(true, raw(start), raw(end));
        if t.start_solid || t.fraction >= 1. || t.normal[2] < 0.7 {
            return None;
        }
        let p = start.lerp(end, t.fraction) + Vec3::Y * 0.01;
        if matches!(h.contents(false, raw(p - Vec3::Y * 0.52)), -5 | -4 | -2) {
            return None;
        }
        return Some(p + Vec3::Y * EYE);
    }
    let near = |b: &&sector42_physics::Aabb| {
        eye.x > b.min.x - 0.3
            && eye.x < b.max.x + 0.3
            && eye.z > b.min.z - 0.3
            && eye.z < b.max.z + 0.3
    };
    let top = eye.y - 1.65;
    let ground = arena
        .boxes
        .iter()
        .filter(near)
        .filter(|b| b.max.y <= top && b.max.y >= top - range)
        .map(|b| b.max.y)
        .max_by(f32::total_cmp)?;
    if arena
        .boxes
        .iter()
        .filter(near)
        .any(|b| b.max.y > ground && b.min.y < ground + 1.8)
    {
        return None;
    }
    Some(eye.with_y(ground + 1.65))
}

fn adjacent(arena: &Arena, eye: Vec3, step: Vec3) -> Option<Vec3> {
    let up = Vec3::Y * if arena.hulls.is_some() { 0.55 } else { 0.34 };
    let next = floor(arena, eye + up + step, 1.3)?;
    if let Some(h) = arena.hulls {
        let a = eye - Vec3::Y * EYE;
        let b = next - Vec3::Y * EYE;
        let y = a.y.max(b.y) + 0.01;
        if h.trace(true, raw(a.with_y(y)), raw(b.with_y(y))).fraction < 1. {
            return None;
        }
    } else if arena.cast(eye, next) < 1. {
        return None;
    }
    Some(next)
}

// Bounded breadth-first search. Retain the first step of each path, and
// approach the best frontier if the target isn't visible within this budget.
fn detour(arena: &Arena, start: Vec3, target: Vec3) -> Vec3 {
    let mut queue = vec![(start, start, 0i32, 0i32)];
    let mut seen = BTreeSet::new();
    let mut best = start;
    let mut cost = start.distance_squared(target);
    let mut i = 0;
    while i < queue.len() && i < 192 {
        let (p, first, x, z) = queue[i];
        i += 1;
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let key = (x + dx, z + dz, (p.y * 1.5).round() as i32);
            if seen.contains(&key) {
                continue;
            }
            let step = vec3(dx as f32, 0., dz as f32) * 0.95;
            let Some(q) = adjacent(arena, p, step) else {
                continue;
            };
            seen.insert(key);
            let dir = if i == 1 { q } else { first };
            let d = q.distance_squared(target);
            if arena.cast(q, target) >= 1. {
                return dir;
            }
            if d < cost {
                best = dir;
                cost = d;
            }
            queue.push((q, dir, x + dx, z + dz));
        }
    }
    best
}

fn spawn(arena: &Arena, eye: Vec3, aim: Vec3, round: u8) -> Vec3 {
    let forward = aim.with_y(0.).normalize_or_zero();
    let right = forward.cross(Vec3::Y);
    let mut best = None;
    let mut score = f32::NEG_INFINITY;
    // Use real spawn and item positions, plus a fan of nearby floor probes
    // for sparse maps or respawns far from the original start.
    let fan = (0..36).map(|i| {
        let angle = i as f32 * 2.4 + [0., -0.8, 0.68, 1.25, -1.3][round as usize % 5];
        let offset = (forward * angle.cos() + right * angle.sin()) * [9., 5., 12.][i % 3];
        eye + offset + Vec3::Y
    });
    let markers = arena.markers.iter().take(96).map(|v| *v + Vec3::Y * 1.1);
    for p in fan.chain(markers) {
        let Some(q) = floor(arena, p, 5.) else {
            continue;
        };
        let delta = q - eye;
        let dist = delta.length();
        if !(2.4..=36.).contains(&dist) {
            continue;
        }
        let visible = arena.cast(eye, q) == 1.;
        let value =
            if visible { 18. } else { 0. } - (dist - 9.).abs() + forward.dot(delta / dist) * 4.;
        if value > score {
            best = Some(q);
            score = value;
        }
        if visible && value > 18. && dist > 5. {
            break;
        }
    }
    best.unwrap_or_else(|| detour(arena, eye, eye + forward * 5.))
}

pub struct Duel {
    pub health: u8,
    pub points: u8,
    pub rival_points: u8,
    pub events: u8,
    pub rival_health: u8,
    skill: f32,
    body: Option<Body>,
    target: Vec3,
    last_aim: Vec3,
    rethink: f32,
    reload: f32,
    fire_in: f32,
    time: f32,
    hidden: f32,
    stride: f32,
    muzzle: f32,
    hit: f32,
    respawn: f32,
    hazard: f32,
}

impl Duel {
    pub fn new(difficulty: u8) -> Self {
        Self {
            skill: difficulty.clamp(1, 5) as f32,
            health: 100,
            points: 0,
            rival_points: 0,
            events: 0,
            rival_health: 100,
            body: None,
            target: Vec3::ZERO,
            last_aim: Vec3::ZERO,
            rethink: 0.,
            reload: 0.,
            fire_in: 0.,
            time: 0.,
            hidden: 0.,
            stride: 0.,
            muzzle: 0.,
            hit: 0.,
            respawn: 0.,
            hazard: 0.,
        }
    }
    pub fn complete(&self) -> bool {
        self.points == LIMIT || self.rival_points == LIMIT
    }
    pub fn bearing(&self, eye: Vec3, yaw: f32) -> f32 {
        let Some(bot) = &self.body else {
            return f32::NAN;
        };
        let v = bot.eye() - eye;
        v.x.atan2(-v.z) - yaw
    }
    pub fn camera(&self, data: &mut [[f32; 4]; 13]) {
        if let Some(body) = &self.body {
            data[9] = body.eye().extend(1.).to_array();
            data[10] = [self.stride, self.muzzle, self.hit, self.time];
        }
        data[12][2] = 2.;
        data[12][3] = ((self.reload - 0.07) * 8.).max(0.);
    }
    fn point(&mut self, won: bool) {
        if won {
            self.points += 1;
            self.events |= KILL;
        } else {
            self.rival_points += 1;
            self.events |= LOST_POINT;
        }
        self.body = None;
        self.respawn = 1.15;
    }
    pub fn fall(&mut self) {
        self.events = 0;
        if self.body.is_some() && !self.complete() {
            self.health = 0;
            self.point(false);
        }
    }
    // Return true if the player needs to be placed back at the start.
    pub fn update(&mut self, dt: f32, arena: &Arena, eye: Vec3, dir: Vec3, firing: bool) -> bool {
        self.events = 0;
        if self.complete() {
            return false;
        }
        self.time += dt;
        self.reload = (self.reload - dt).max(0.);
        self.muzzle = (self.muzzle - dt).max(0.);
        self.hit = (self.hit - dt).max(0.);
        if self.body.is_none() {
            self.respawn -= dt;
            if self.respawn > 0. {
                return false;
            }
            let p = spawn(arena, eye, dir, self.points + self.rival_points);
            self.body = Some(Body::new(arena.hulls.is_some(), p));
            // Relocating a stuck bot is not a new round.
            if self.health == 0 || self.rival_health == 0 {
                self.health = 100;
                self.rival_health = 100;
            }
            self.fire_in = 2.2 - 0.24 * self.skill;
            self.last_aim = eye;
            self.rethink = 0.;
            self.hidden = 0.;
        }
        let bot = self.body.as_ref().unwrap().eye();
        let delta = eye - bot;
        let visible = arena.cast(bot, eye) == 1.;
        if firing && self.reload <= 0. {
            self.events |= SHOT;
            self.reload = 0.19;
            let wall = arena.cast(eye, eye + dir * 80.) * 80.;
            // Sphere chain follows the helmet, torso and legs.
            for (height, radius, damage) in [
                (0., 0.28, 50),
                (-0.49, 0.44, 34),
                (-1.04, 0.37, 26),
                (-1.39, 0.31, 26),
            ] {
                let v = bot + Vec3::Y * height - eye;
                let t = v.dot(dir);
                if t > 0. && t < wall && (v - t * dir).length_squared() < radius * radius {
                    self.rival_health = self.rival_health.saturating_sub(damage);
                    self.hit = 0.12;
                    self.events |= HIT;
                    if self.rival_health == 0 {
                        self.point(true);
                        return false;
                    }
                    break;
                }
            }
        }
        self.hazard -= dt;
        if let Some(h) = arena.hulls
            && self.hazard <= 0.
            && matches!(h.contents(false, raw(eye - Vec3::Y * 1.22)), -5 | -4)
        {
            self.hazard = 0.5;
            self.health = self.health.saturating_sub(15);
            self.events |= HURT;
        }
        self.rethink -= dt;
        if visible {
            self.hidden = 0.;
            self.fire_in -= dt;
            if self.fire_in <= 0. {
                self.muzzle = 0.14;
                self.events |= RETURN_FIRE;
                let error = (self.last_aim - eye).length();
                if error < 0.7 + self.skill * 0.17 {
                    self.health = self.health.saturating_sub(9 + self.skill as u8 * 3);
                    self.events |= HURT;
                }
                self.fire_in = 1.25 - self.skill * 0.145;
            }
            // Less-skilled bots track moving targets more slowly.
            self.last_aim = self
                .last_aim
                .lerp(eye, 1. - (-dt * (1.9 + self.skill * 0.9)).exp());
        } else {
            self.fire_in = self.fire_in.max(0.55);
            self.hidden += dt;
        }
        if self.health == 0 {
            self.point(false);
            return true;
        }
        if self.hidden > 9. || bot.y < eye.y - 48. {
            // Recover from disconnected platforms and missing scripted lifts.
            self.body = None;
            self.respawn = 0.6;
            return false;
        }
        if self.rethink <= 0. {
            self.rethink = if visible { 0.19 } else { 0.45 };
            let forward = delta.with_y(0.).normalize_or_zero();
            if visible {
                let lateral = forward.cross(Vec3::Y) * (self.time * 1.9).sin();
                let step = forward * (delta.length() - 6.).clamp(-1., 1.) + lateral * 0.85;
                self.target = adjacent(arena, bot, step.clamp_length_max(1.) * 0.92).unwrap_or(bot);
            } else {
                self.target = detour(arena, bot, eye);
            }
        }
        let speed = 0.34 + 0.1 * self.skill;
        let to_target = (self.target - bot).with_y(0.);
        let max_speed = to_target.length() / (dt.max(0.001) * 6.);
        let wish = to_target.normalize_or_zero() * speed.min(max_speed);
        let body = self.body.as_mut().unwrap();
        body.step(arena, dt, wish);
        self.stride += body.eye().distance(bot) * 4.8;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sector42_physics::Aabb;
    #[test]
    fn path_steps_around_cover() {
        let walls = [
            Aabb {
                min: vec3(-12., -1., -12.),
                max: vec3(12., 0., 12.),
            },
            Aabb {
                min: vec3(-0.6, 0., -1.),
                max: vec3(0.6, 3., 1.),
            },
        ];
        let arena = Arena {
            hulls: None,
            boxes: &walls,
            markers: &[],
        };
        let start = vec3(-2., 1.65, 0.);
        let goal = vec3(2., 1.65, 0.);
        assert!(arena.cast(start, goal) < 1.);
        let mut duel = Duel::new(5);
        duel.body = Some(Body::new(false, start));
        duel.last_aim = goal;
        duel.update(1. / 60., &arena, goal, Vec3::NEG_X, true);
        assert_eq!(duel.events, SHOT);
        assert_eq!((duel.health, duel.rival_health), (100, 100));
        let mut p = start;
        for _ in 0..8 {
            let next = detour(&arena, p, goal);
            assert_eq!(arena.cast(p, next), 1.);
            p = next;
            if arena.cast(p, goal) == 1. {
                break;
            }
        }
        assert!(p.z.abs() > 1.);
        assert_eq!(arena.cast(p, goal), 1.);
    }
    #[test]
    fn falls_count_once_and_relocation_preserves_damage() {
        let station = crate::station();
        let arena = Arena {
            hulls: None,
            boxes: &station.solids,
            markers: &[],
        };
        let mut duel = Duel::new(3);
        let step = |d: &mut Duel| {
            d.update(
                0.1,
                &arena,
                station.spawn + Vec3::Y * 1.65,
                Vec3::NEG_Z,
                false,
            )
        };
        step(&mut duel);
        duel.health = 47;
        duel.rival_health = 26;
        duel.body = None;
        step(&mut duel);
        assert_eq!((duel.health, duel.rival_health), (47, 26));
        duel.fall();
        duel.fall();
        for _ in 0..12 {
            step(&mut duel);
        }
        assert_eq!(duel.rival_points, 1);
        assert_eq!((duel.health, duel.rival_health), (100, 100));
    }
    #[test]
    fn rounds_and_match_end() {
        let station = crate::station();
        let arena = Arena {
            hulls: None,
            boxes: &station.solids,
            markers: &[],
        };
        let eye = station.spawn + Vec3::Y * 1.65;
        for fire in [true, false] {
            let mut duel = Duel::new(3);
            for _ in 0..5400 {
                let dir = duel
                    .body
                    .as_ref()
                    .map(|b| (b.eye() - eye).normalize())
                    .unwrap_or(Vec3::NEG_Z);
                duel.update(1. / 60., &arena, eye, dir, fire);
                if duel.complete() {
                    break;
                }
            }
            assert!(duel.complete());
            assert_eq!(duel.points == LIMIT, fire);
            assert_eq!(duel.rival_points == LIMIT, !fire);
        }
    }
}
