//! Single-player skirmish. The rival shares the player's movement and world
//! collision. Use AAS routes where available, with local search as fallback.
use crate::{
    aas::Navigation,
    arsenal::{Arsenal, Weapon},
    combat::{Arena, HIT, HURT, KILL, SHOT},
    items::{Inventory, Item},
    walk::{Walker, raw},
};
use glam::{Vec3, vec3};
use sector42_physics::Player;
use std::{collections::BTreeSet, rc::Rc};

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
    fn step(&mut self, arena: &Arena, dt: f32, wish: Vec3, jump: bool, haste: bool) {
        match self {
            Self::Map(w) => {
                w.haste = haste;
                w.update(dt, wish, false, jump, arena.hulls.unwrap());
            }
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

/// Interpolated OpenArena character settings for the selected skill.
#[derive(Clone, Copy)]
pub struct Profile {
    pub attack: f32,
    pub accuracy: f32,
    pub reaction: f32,
    pub aggression: f32,
    pub jumper: f32,
}

pub struct Duel {
    pub arena_mode: bool,
    pub items: Vec<Item>,
    pub pickup: Option<&'static str>,
    pub inventory: Inventory,
    pub starter: Weapon,
    pub rival: Inventory,
    pub rival_gun: Arsenal,
    navigation: Option<Rc<Navigation>>,
    pub profile: Profile,
    jump_in: f32,
    burst: f32,
    chase: Vec3,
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
    pub arsenal: crate::arsenal::Arsenal,
    fire_in: f32,
    time: f32,
    hidden: f32,
    stalled: f32,
    retries: u8,
    stride: f32,
    muzzle: f32,
    hit: f32,
    respawn: f32,
    hazard: f32,
}

impl Duel {
    pub fn new(difficulty: u8) -> Self {
        Self {
            arena_mode: false,
            items: Vec::new(),
            pickup: None,
            inventory: Inventory::default(),
            starter: Weapon::Machine,
            rival: Inventory::default(),
            rival_gun: Arsenal::default(),
            navigation: None,
            profile: Profile {
                attack: 0.75,
                accuracy: 0.75,
                reaction: 13. / 6.,
                aggression: 0.75,
                jumper: 2. / 3.,
            },
            jump_in: 0.,
            burst: 0.,
            chase: Vec3::ZERO,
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
            arsenal: Default::default(),
            fire_in: 0.,
            time: 0.,
            hidden: 0.,
            stalled: 0.,
            retries: 0,
            stride: 0.,
            muzzle: 0.,
            hit: 0.,
            respawn: 0.,
            hazard: 0.,
        }
    }
    pub fn enable_arena(&mut self, hulls: &sector42_bsp::Hulls, nav: Option<Rc<Navigation>>) {
        self.arena_mode = true;
        self.items = Item::place(hulls);
        self.navigation = nav;
        self.arsenal.weapon = self.starter;
        self.rival_gun.weapon = Weapon::Machine;
    }
    pub fn equip(&mut self, id: &str) {
        let w = Weapon::from_id(id);
        if self.arena_mode && self.time == 0. {
            self.starter = w;
            self.inventory = Inventory::default();
            self.inventory.starter(w);
        }
        if !self.arena_mode || self.inventory.ready(w) {
            self.arsenal.weapon = w;
        }
    }
    #[cfg(test)]
    pub fn visible_to(&self, eye: Vec3, hulls: &sector42_bsp::Hulls) -> bool {
        self.body
            .as_ref()
            .is_some_and(|bot| hulls.trace(false, raw(eye), raw(bot.eye())).fraction >= 1.)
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
    pub fn camera(&self, data: &mut [[f32; 4]; 21]) {
        if let Some(body) = &self.body {
            data[9] = body.eye().extend(1.).to_array();
            data[10] = [self.stride, self.muzzle, self.hit, self.time];
        }
        data[12][2] = 2.;
        data[12][3] = self.arsenal.flash;
        if self.rival_gun.projectiles() {
            self.arsenal.camera(&mut data[13..17]);
            self.rival_gun.camera(&mut data[17..]);
        } else {
            self.arsenal.camera(&mut data[13..]);
        }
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
        self.retries = 0;
        self.arsenal.reset();
        self.rival_gun.reset();
        self.burst = 0.;
    }
    pub fn fall(&mut self) {
        self.events = 0;
        self.pickup = None;
        if self.body.is_some() && !self.complete() {
            self.health = 0;
            self.point(false);
        }
    }
    // The bot fires real swept rounds and leads its aim through a delayed
    // view of the target. Cover blocks both tracking and new bursts.
    fn attack(&mut self, dt: f32, arena: &Arena, bot: Vec3, eye: Vec3, visible: bool) {
        use Weapon::*;
        let profile = self.profile;
        if visible {
            if self.hidden > 0. {
                // Brake on acquiring sight of the target instead of following
                // the previous AAS waypoint past a narrow opening.
                self.rethink = 0.;
                self.target = bot;
            }
            self.chase = eye;
            self.hidden = 0.;
            self.fire_in -= dt;
            let response = 2. + profile.accuracy * 7.;
            self.last_aim = self.last_aim.lerp(eye, 1. - (-dt * response).exp());
            if self.fire_in <= 0. {
                let dist = eye.distance(bot);
                let choices = if dist < 5. {
                    [Shotgun, Lightning, Plasma, Rail, Machine, Gauntlet]
                } else {
                    [Rail, Bfg, Rocket, Plasma, Lightning, Machine]
                };
                self.rival_gun.weapon = choices
                    .into_iter()
                    .find(|&w| self.rival.ready(w))
                    .unwrap_or(Gauntlet);
                self.burst = 0.18 + profile.attack * 0.27;
                self.fire_in = self.burst + 0.95 - profile.attack * 0.6;
            }
        } else {
            self.fire_in = self.fire_in.max(0.22 + profile.reaction * 0.18);
            self.burst = 0.;
            self.hidden += dt;
        }
        let forward = self.last_aim - bot;
        let spread = (1. - profile.accuracy) * 0.13 + 0.008;
        let jitter = vec3(
            (self.time * 10.).sin(),
            (self.time * 8.).cos() * 0.55,
            (self.time * 13.).cos(),
        );
        let chest = eye - Vec3::Y * 0.42;
        let drop = if arena.cast(bot, chest) == 1. {
            0.42
        } else {
            0.
        };
        let target = forward - Vec3::Y * drop + jitter * spread * forward.length().min(9.);
        let gun = self.rival_gun.weapon;
        let fire = self.burst > 0. && self.rival.ready(gun);
        self.burst -= dt;
        let (mut damage, recoil) =
            self.rival_gun
                .update(dt, arena, bot, target.normalize_or_zero(), eye, fire);
        if self.rival_gun.shot {
            self.rival.take_shot(gun);
            self.events |= RETURN_FIRE;
            self.muzzle = 0.14;
        }
        if self.rival.quad > 0. {
            damage = damage.saturating_mul(3);
        }
        if damage > 0 {
            self.health = self.health.saturating_sub(self.inventory.absorb(damage));
            self.events |= HURT;
        }
        self.rival_health = self.rival_health.saturating_sub(self.rival.absorb(recoil));
    }
    // Return true if the player needs to be placed back at the start.
    pub fn update(&mut self, dt: f32, arena: &Arena, eye: Vec3, dir: Vec3, firing: bool) -> bool {
        self.events = 0;
        self.pickup = None;
        if self.complete() {
            return false;
        }
        self.time += dt;
        self.jump_in -= dt;
        for item in &mut self.items {
            item.remaining = (item.remaining - dt).max(0.);
        }

        self.muzzle = (self.muzzle - dt).max(0.);
        self.hit = (self.hit - dt).max(0.);
        if self.body.is_none() {
            self.respawn -= dt;
            if self.respawn > 0. {
                return false;
            }
            let p = spawn(
                arena,
                eye,
                dir,
                self.points + self.rival_points + self.retries,
            );
            self.stalled = 0.;
            self.body = Some(Body::new(arena.hulls.is_some(), p));
            // Relocating a stuck bot is not a new round.
            if self.health == 0 || self.rival_health == 0 {
                self.health = 100;
                self.rival_health = 100;
                if self.arena_mode {
                    self.inventory = Inventory::default();
                    self.inventory.starter(self.starter);
                    self.arsenal.weapon = self.starter;
                    self.rival = Inventory::default();
                    self.rival_gun.weapon = Weapon::Machine;
                }
            }
            self.fire_in = if self.arena_mode {
                0.5 + self.profile.reaction * 0.55
            } else {
                2.2 - 0.24 * self.skill
            };
            self.chase = eye;
            self.last_aim = eye;
            self.rethink = 0.;
            self.hidden = 0.;
        }
        let bot = self.body.as_ref().unwrap().eye();
        let delta = eye - bot;
        let visible = arena.cast(bot, eye) == 1.;
        if self.arena_mode {
            self.inventory.tick(dt, &mut self.health);
            self.rival.tick(dt, &mut self.rival_health);
            self.pickup = self
                .inventory
                .collect(&mut self.items, &mut self.health, eye, arena);
            self.rival
                .collect(&mut self.items, &mut self.rival_health, bot, arena);
        }
        self.arsenal.haste = self.inventory.haste > 0.;
        self.rival_gun.haste = self.rival.haste > 0.;
        let weapon = self.arsenal.weapon;
        let (mut damage, recoil) = self.arsenal.update(
            dt,
            arena,
            eye,
            dir,
            bot,
            firing && (!self.arena_mode || self.inventory.ready(weapon)),
        );
        if self.inventory.quad > 0. {
            damage = damage.saturating_mul(3);
        }
        if self.arena_mode && self.arsenal.shot {
            self.inventory.take_shot(weapon);
        }
        if self.arsenal.shot {
            self.events |= SHOT;
        }
        if recoil > 0 {
            self.health = self.health.saturating_sub(self.inventory.absorb(recoil));
            self.events |= HURT;
        }
        if damage > 0 {
            self.rival_health = self.rival_health.saturating_sub(self.rival.absorb(damage));
            self.hit = 0.12;
            self.events |= HIT;
            if self.rival_health == 0 {
                self.point(true);
                return false;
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
        if self.arena_mode {
            self.attack(dt, arena, bot, eye, visible);
            if self.rival_health == 0 {
                self.point(true);
                return false;
            }
        } else if visible {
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
        if self.arena_mode {
            self.stalled = if self.events & (HIT | HURT) != 0 {
                0.
            } else {
                self.stalled + dt
            };
        }
        if self.hidden > 9. || bot.y < eye.y - 48. || self.stalled > 10. {
            self.retries = (self.retries + 1) % 5;
            // Recover from disconnected platforms and missing scripted lifts.
            self.body = None;
            self.respawn = 0.6;
            return false;
        }
        let mut jump = false;
        if self.rethink <= 0. {
            self.rethink = if visible { 0.19 } else { 0.45 };
            let forward = delta.with_y(0.).normalize_or_zero();
            let supply = if self.arena_mode && self.stalled < 3. && self.health > 30 {
                let radius = if !visible || self.rival_health < 45 {
                    17.
                } else {
                    6. - self.profile.aggression * 3.
                };
                Item::goal(&self.items, &self.rival, self.rival_health, bot, radius)
            } else {
                None
            };
            let supply = supply.filter(|&p| {
                !visible
                    || (arena.cast(bot, p) == 1.
                        && arena.cast(p, eye) == 1.
                        && (p.y - bot.y).abs() < 1.)
            });
            if self.arena_mode && (!visible || supply.is_some() || self.stalled > 4.) {
                let goal = supply.unwrap_or(if self.hidden < 2. { self.chase } else { eye });
                if let Some((target, leap)) =
                    self.navigation.as_ref().and_then(|nav| nav.next(bot, goal))
                {
                    self.rethink = 0.1;
                    self.target = target;
                    jump = leap;
                } else {
                    self.target = detour(arena, bot, goal);
                }
            } else if visible {
                let lateral = forward.cross(Vec3::Y) * (self.time * 1.9).sin();
                let distance = if self.arena_mode {
                    if self.jump_in <= 0.
                        && self.profile.jumper > 0.
                        && self.muzzle > 0.
                        && self.time > 2.
                    {
                        jump = true;
                        self.jump_in = 2.8 / self.profile.jumper;
                    }
                    match self.rival_gun.weapon {
                        Weapon::Gauntlet => 0.6,
                        Weapon::Shotgun => 3.,
                        Weapon::Rail | Weapon::Rocket => 10.,
                        _ => 8. - 3. * self.profile.aggression,
                    }
                } else {
                    6.
                };
                let step = forward * (delta.length() - distance).clamp(-1., 1.) + lateral * 0.85;
                let step = step.clamp_length_max(1.) * 0.92;
                self.target = adjacent(arena, bot, step)
                    .filter(|&p| {
                        !self.arena_mode
                            || (arena.cast(p, eye) == 1.
                                && adjacent(arena, p, step * 0.7)
                                    .is_some_and(|q| arena.cast(q, eye) == 1.))
                    })
                    .unwrap_or(bot);
                jump &= self.target != bot;
                if self.arena_mode
                    && self.fire_in > 0.
                    && self.rival_gun.weapon != Weapon::Gauntlet
                    && (self.health <= 30 || self.stalled > 1.)
                {
                    self.target = bot;
                    jump = false;
                }
            } else {
                self.target = detour(arena, bot, eye);
            }
        }
        let speed = if jump {
            1.
        } else if self.arena_mode {
            0.35 + 0.55 * self.profile.attack
        } else {
            0.34 + 0.1 * self.skill
        };
        let to_target = (self.target - bot).with_y(0.);
        let max_speed = to_target.length() / (dt.max(0.001) * 6.);
        let wish = to_target.normalize_or_zero() * speed.min(max_speed);
        let body = self.body.as_mut().unwrap();
        body.step(arena, dt, wish, jump, self.rival.haste > 0.);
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
