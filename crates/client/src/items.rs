//! Shared world pickups for an OpenArena duel. Quantities use map overrides
//! where provided. Entity positions are in BSP units until placed on the floor.
use crate::{arsenal::Weapon, combat::Arena, walk::world};
use Weapon::*;
use glam::Vec3;
use sector42_bsp::Hulls;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Benefit {
    Health,
    Armor,
    Gun(Weapon),
    Ammo(Weapon),
    Quad,
    Regen,
    Haste,
}

#[derive(Clone)]
pub struct Item {
    pub model: &'static str,
    pub pos: Vec3,
    pub remaining: f32,
    benefit: Benefit,
    amount: u8,
    respawn: f32,
}

impl Item {
    fn new(class: &str) -> Option<Self> {
        use Benefit::*;
        let (benefit, amount, model) = match class {
            "item_health_small" => (Health, 5, "health/small_cross"),
            "item_health" => (Health, 25, "health/medium_cross"),
            "item_health_large" => (Health, 50, "health/large_cross"),
            "item_health_mega" => (Health, 100, "health/mega_cross"),
            "item_armor_shard" => (Armor, 5, "armor/shard"),
            "item_armor_combat" => (Armor, 50, "armor/armor_yel"),
            "item_armor_body" => (Armor, 100, "armor/armor_red"),
            "item_haste" => (Haste, 30, "instant/haste"),
            "item_quad" => (Quad, 30, "instant/quad"),
            "item_regen" => (Regen, 30, "instant/regen"),
            "weapon_machinegun" => (Gun(Machine), 40, "machinegun"),
            "weapon_shotgun" => (Gun(Shotgun), 10, "shotgun"),
            "weapon_grenadelauncher" => (Gun(Grenade), 10, "grenadel"),
            "weapon_rocketlauncher" => (Gun(Rocket), 10, "rocketl"),
            "weapon_lightning" => (Gun(Lightning), 100, "lightning"),
            "weapon_railgun" => (Gun(Rail), 10, "railgun"),
            "weapon_plasmagun" => (Gun(Plasma), 50, "plasma"),
            "weapon_bfg" => (Gun(Bfg), 20, "bfg"),
            "ammo_bullets" => (Ammo(Machine), 50, "ammo/machinegunam"),
            "ammo_shells" => (Ammo(Shotgun), 10, "ammo/shotgunam"),
            "ammo_grenades" => (Ammo(Grenade), 5, "ammo/grenadeam"),
            "ammo_rockets" => (Ammo(Rocket), 5, "ammo/rocketam"),
            "ammo_lightning" => (Ammo(Lightning), 60, "ammo/lightningam"),
            "ammo_slugs" => (Ammo(Rail), 10, "ammo/railgunam"),
            "ammo_cells" => (Ammo(Plasma), 30, "ammo/plasmaam"),
            "ammo_bfg" => (Ammo(Bfg), 15, "ammo/bfgam"),
            _ => return None,
        };
        let respawn = match benefit {
            Health => 35.,
            Armor => 25.,
            Gun(_) => 5.,
            Ammo(_) => 40.,
            Quad | Regen | Haste => 120.,
        };
        Some(Self {
            model,
            benefit,
            amount,
            respawn,
            pos: Vec3::ZERO,
            remaining: 0.,
        })
    }

    pub fn place(hulls: &Hulls) -> Vec<Self> {
        let mut items = Vec::new();
        for entity in hulls.pickups() {
            let Some(mut item) = Self::new(&entity.class) else {
                continue;
            };
            let mut p = entity.origin;
            if !entity.suspended {
                let mut end = p;
                end[2] -= 4096.;
                let hit = hulls.trace(false, p, end);
                if hit.start_solid || hit.fraction >= 1. {
                    continue;
                }
                p[2] += 15. - 4096. * hit.fraction;
            }
            item.pos = world(p);
            if entity.wait != 0. {
                item.respawn = if entity.wait < 0. {
                    f32::INFINITY
                } else {
                    entity.wait
                };
            }
            if entity.count > 0 {
                item.amount = entity.count.min(200) as u8;
            }
            items.push(item);
        }
        items.sort_by_key(|item| item.model);
        items
    }

    fn max_health(&self) -> u8 {
        if matches!(self.model, "health/mega_cross" | "health/small_cross") {
            200
        } else {
            100
        }
    }

    fn value(&self, inventory: &Inventory, hp: u8) -> f32 {
        match self.benefit {
            Benefit::Health if hp < self.max_health() => {
                (self.amount as f32).min((self.max_health() - hp) as f32)
                    * if hp < 55 { 2. } else { 1. }
            }
            Benefit::Armor if inventory.armor < 200 => self.amount as f32 * 0.8,
            Benefit::Gun(w) if !inventory.owns(w) => 55.,
            Benefit::Gun(w) | Benefit::Ammo(w) if inventory.ammo[w as usize] < 200 => 8.,
            Benefit::Quad | Benefit::Regen | Benefit::Haste => 110.,
            _ => 0.,
        }
    }

    pub fn goal(
        items: &[Self],
        inventory: &Inventory,
        hp: u8,
        from: Vec3,
        radius: f32,
    ) -> Option<Vec3> {
        let mut best = None;
        let mut score = 2.;
        for item in items.iter().filter(|item| item.remaining <= 0.) {
            let goal = item.pos + Vec3::Y;
            let dist = from.distance(goal);
            let weight = item.value(inventory, hp) / (1. + dist);
            if dist < radius && weight > score {
                score = weight;
                best = Some(goal);
            }
        }
        best
    }
}

pub struct Inventory {
    pub armor: u8,
    pub quad: f32,
    pub regen: f32,
    pub haste: f32,
    pub weapons: u16,
    pub ammo: [u8; 10],
    tick: f32,
}

impl Default for Inventory {
    fn default() -> Self {
        Self {
            weapons: 1 << Machine as u8 | 1 << Gauntlet as u8,
            ammo: [0, 0, 100, 0, 0, 0, 0, 0, 0, 0],
            armor: 0,
            quad: 0.,
            regen: 0.,
            haste: 0.,
            tick: 1.,
        }
    }
}

impl Inventory {
    pub fn owns(&self, w: Weapon) -> bool {
        self.weapons & (1 << w as u8) != 0
    }
    pub fn ready(&self, w: Weapon) -> bool {
        matches!(w, Pulse | Gauntlet) || (self.owns(w) && self.ammo[w as usize] > 0)
    }
    pub fn take_shot(&mut self, w: Weapon) {
        let n = &mut self.ammo[w as usize];
        *n = n.saturating_sub(1);
    }
    pub fn absorb(&mut self, damage: u8) -> u8 {
        let saved = self.armor.min((damage as u16 * 2).div_ceil(3) as u8);
        self.armor -= saved;
        damage - saved
    }
    fn grant(&mut self, w: Weapon, count: u8) {
        self.weapons |= 1 << w as u8;
        let ammo = &mut self.ammo[w as usize];
        *ammo = if *ammo < count {
            count
        } else {
            (*ammo + 1).min(200)
        };
    }
    pub fn starter(&mut self, w: Weapon) {
        if !self.owns(w) && w != Pulse {
            self.grant(
                w,
                match w {
                    Lightning => 100,
                    Plasma => 50,
                    Bfg => 20,
                    _ => 10,
                },
            );
        }
    }
    pub fn tick(&mut self, dt: f32, hp: &mut u8) {
        self.quad = (self.quad - dt).max(0.);
        self.haste = (self.haste - dt).max(0.);
        self.regen = (self.regen - dt).max(0.);
        self.tick -= dt;
        if self.tick <= 0. {
            self.tick += 1.;
            if self.regen > 0. {
                *hp = (*hp + if *hp < 100 { 15 } else { 5 }).min(200);
            } else if *hp > 100 {
                *hp -= 1;
            }
            if self.armor > 100 {
                self.armor -= 1;
            }
        }
    }
    pub fn collect(
        &mut self,
        items: &mut [Item],
        hp: &mut u8,
        eye: Vec3,
        arena: &Arena,
    ) -> Option<&'static str> {
        let center = eye - Vec3::Y * (22. / 32.);
        let mut picked = None;
        for item in items {
            if item.remaining > 0. {
                continue;
            }
            let delta = (center - item.pos).abs();
            if delta.x > 1.25
                || delta.z > 1.25
                || delta.y > 1.125
                || item.value(self, *hp) == 0.
                || arena.cast(center, item.pos) < 1.
            {
                continue;
            }
            let n = item.amount;
            match item.benefit {
                Benefit::Health => *hp = hp.saturating_add(n).min(item.max_health()),
                Benefit::Armor => self.armor = self.armor.saturating_add(n).min(200),
                Benefit::Gun(w) => self.grant(w, n),
                Benefit::Ammo(w) => {
                    let ammo = &mut self.ammo[w as usize];
                    *ammo = ammo.saturating_add(n).min(200);
                }
                Benefit::Quad => self.quad += n as f32,
                Benefit::Haste => self.haste += n as f32,
                Benefit::Regen => self.regen += n as f32,
            }
            picked = Some(item.model);
            item.remaining = item.respawn;
        }
        picked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::duel::Duel;
    use sector42_physics::Aabb;

    const EYE: Vec3 = Vec3::new(0., 22. / 32., 0.);
    const EMPTY: Arena<'static> = Arena {
        hulls: None,
        boxes: &[],
        markers: &[],
    };

    #[test]
    fn regular_health_is_left_for_an_injured_rival() {
        let mut pack = [Item::new("item_health").unwrap()];
        let mut first = Inventory::default();
        let mut second = Inventory::default();
        let (mut full, mut hurt) = (100, 90);
        assert!(first.collect(&mut pack, &mut full, EYE, &EMPTY).is_none());
        assert_eq!(pack[0].remaining, 0.);
        assert!(second.collect(&mut pack, &mut hurt, EYE, &EMPTY).is_some());
        assert_eq!(hurt, 100);
        assert_eq!(pack[0].remaining, 35.);
        full = 70;
        assert!(first.collect(&mut pack, &mut full, EYE, &EMPTY).is_none());
        assert_eq!(full, 70);
    }

    #[test]
    fn overheal_and_armor_cap_decay_and_absorb_damage() {
        let mut bag = Inventory::default();
        let mut hp = 100;
        let mut items = [
            "item_health_small",
            "item_health_mega",
            "item_armor_body",
            "item_armor_body",
            "item_armor_shard",
        ]
        .map(|id| Item::new(id).unwrap());
        bag.collect(&mut items, &mut hp, EYE, &EMPTY);
        assert_eq!((hp, bag.armor), (200, 200));
        assert!(items[0].remaining > 0.);
        assert_eq!(items[4].remaining, 0.);
        bag.tick(1., &mut hp);
        assert_eq!((hp, bag.armor), (199, 199));
        assert_eq!(bag.absorb(10), 3);
        assert_eq!(bag.armor, 192);
        bag.armor = 4;
        assert_eq!(bag.absorb(10), 6);
        assert_eq!(bag.absorb(10), 10);
    }

    #[test]
    fn ammo_is_shared_but_does_not_unlock_the_weapon() {
        let mut bag = Inventory::default();
        let mut rival = Inventory::default();
        let mut hp = 100;
        let mut ammo = [Item::new("ammo_rockets").unwrap()];
        let mut gun = [Item::new("weapon_rocketlauncher").unwrap()];
        assert!(bag.ready(Machine) && bag.ready(Gauntlet));
        bag.collect(&mut ammo, &mut hp, EYE, &EMPTY);
        assert_eq!(bag.ammo[Rocket as usize], 5);
        assert!(!bag.ready(Rocket));
        bag.collect(&mut gun, &mut hp, EYE, &EMPTY);
        assert!(bag.ready(Rocket));
        assert_eq!(bag.ammo[Rocket as usize], 10);
        assert!(rival.collect(&mut ammo, &mut hp, EYE, &EMPTY).is_none());
        assert!(rival.collect(&mut gun, &mut hp, EYE, &EMPTY).is_none());
        assert!(!rival.owns(Rocket));
        for _ in 0..11 {
            bag.take_shot(Rocket);
        }
        assert!(bag.owns(Rocket) && !bag.ready(Rocket));
        assert_eq!(bag.ammo[Machine as usize], 100);
    }

    #[test]
    fn timed_bonuses_expire_and_regeneration_gives_way_to_decay() {
        let mut bag = Inventory::default();
        let mut hp = 90;
        let mut items = ["item_quad", "item_regen", "item_haste"].map(|id| Item::new(id).unwrap());
        bag.collect(&mut items, &mut hp, EYE, &EMPTY);
        assert_eq!((bag.quad, bag.regen, bag.haste), (30., 30., 30.));
        bag.tick(0.5, &mut hp);
        assert_eq!(hp, 90);
        bag.tick(0.5, &mut hp);
        assert_eq!(hp, 105);
        bag.tick(1., &mut hp);
        assert_eq!(hp, 110);
        for _ in 0..28 {
            bag.tick(1., &mut hp);
        }
        assert_eq!((bag.quad, bag.regen, bag.haste), (0., 0., 0.));
        let before = hp;
        bag.tick(1., &mut hp);
        assert_eq!(hp, before - 1);
    }

    #[test]
    fn pickups_must_be_close_and_unobstructed() {
        let wall = Aabb {
            min: Vec3::new(0.4, -1., -1.),
            max: Vec3::new(0.6, 1., 1.),
        };
        let arena = Arena {
            boxes: &[wall],
            ..EMPTY
        };
        let mut items = [Item::new("item_armor_combat").unwrap()];
        items[0].pos = Vec3::X;
        let mut bag = Inventory::default();
        let mut hp = 100;
        assert!(bag.collect(&mut items, &mut hp, EYE, &arena).is_none());
        assert!(
            bag.collect(&mut items, &mut hp, EYE - Vec3::X, &EMPTY)
                .is_none()
        );
        assert!(bag.collect(&mut items, &mut hp, EYE, &EMPTY).is_some());
        assert_eq!(bag.armor, 50);
    }

    #[test]
    fn duel_reactivates_only_respawning_pickups() {
        let floor = Aabb {
            min: Vec3::new(-20., -1., -20.),
            max: Vec3::new(20., 0., 20.),
        };
        let arena = Arena {
            boxes: &[floor],
            ..EMPTY
        };
        let mut duel = Duel::new(3);
        duel.arena_mode = true;
        let mut gun = Item::new("weapon_shotgun").unwrap();
        gun.respawn = 0.25;
        let mut armor = Item::new("item_armor_combat").unwrap();
        armor.respawn = f32::INFINITY;
        duel.items = vec![gun, armor];
        let step = |d: &mut Duel| d.update(0.125, &arena, Vec3::Y * 1.65, Vec3::NEG_Z, false);
        step(&mut duel);
        assert_eq!(duel.inventory.ammo[Shotgun as usize], 10);
        assert_eq!(duel.inventory.armor, 50);
        step(&mut duel);
        assert_eq!(duel.items[0].remaining, 0.125);
        assert!(duel.pickup.is_none());
        step(&mut duel);
        assert_eq!(duel.pickup, Some("shotgun"));
        assert_eq!(duel.inventory.ammo[Shotgun as usize], 11);
        assert_eq!(duel.inventory.armor, 50);
        assert!(duel.items[1].remaining.is_infinite());
    }
}
