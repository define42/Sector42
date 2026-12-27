//! Shared free-for-all entity data for rendering and IBSP collision.
use crate::entities::{position, token};
use std::collections::BTreeMap;

pub(crate) const DEFAULT_GRAVITY: f32 = 800.;

#[derive(Clone, Debug)]
pub struct Pickup {
    /// Authored position in IBSP coordinates before dropping to the floor.
    pub origin: [f32; 3],
    pub class: String,
    /// Zero uses the item's normal quantity.
    pub count: i32,
    /// Respawn delay in seconds, zero for default and -1 for no respawn.
    pub wait: f32,
    pub suspended: bool,
}

pub(crate) struct Metadata {
    pub name: String,
    pub spawns: Vec<([f32; 3], f32)>,
    pub markers: Vec<[f32; 3]>,
}

pub(crate) struct Push {
    pub model: usize,
    pub offset: [f32; 3],
    pub target: [f32; 3],
}

pub(crate) struct Objects {
    pub gravity: f32,
    pub pickups: Vec<Pickup>,
    pub pushes: Vec<Push>,
}

fn includes_ffa(list: &str) -> bool {
    list.split(|ch: char| ch.is_whitespace() || ch == ',')
        .any(|mode| mode.eq_ignore_ascii_case("ffa") || mode == "0")
}

pub(crate) fn read(bytes: &[u8]) -> Result<(Metadata, Objects), String> {
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("IBSP entity list too large".into());
    }
    let text = String::from_utf8_lossy(bytes);
    let mut input = text.trim_end_matches(char::from(0));
    let mut meta = Metadata {
        name: "IBSP46".into(),
        spawns: Vec::new(),
        markers: Vec::new(),
    };
    let mut objects = Objects {
        gravity: DEFAULT_GRAVITY,
        pickups: Vec::new(),
        pushes: Vec::new(),
    };
    let mut targets = BTreeMap::new();
    let mut triggers = Vec::new();
    let mut team_starts = Vec::new();
    loop {
        match token(&mut input)? {
            "" => break,
            "{" => {}
            _ => return Err("Expected IBSP entity".into()),
        }
        let (mut class, mut title, mut origin, mut angle) = ("", "", "", "0");
        let (mut model, mut target, mut targetname) = ("", "", "");
        let (mut count, mut wait, mut flags) = (0, 0., 0);
        let mut enabled = true;
        let mut gravity = None;
        loop {
            let key = token(&mut input)?;
            if key == "}" {
                break;
            }
            if key.is_empty() {
                return Err("Unclosed IBSP entity".into());
            }
            let value = token(&mut input)?.trim();
            match key {
                "classname" => class = value,
                "origin" => origin = value,
                "message" => title = value,
                "angle" => angle = value,
                "angles" => angle = value.split_whitespace().nth(1).unwrap_or("0"),
                "gravity" => gravity = value.parse::<f32>().ok(),
                "target" => target = value,
                "targetname" => targetname = value,
                "model" => model = value,
                "count" => count = value.parse::<i32>().unwrap_or(0),
                "wait" => wait = value.parse::<f32>().unwrap_or(0.),
                "spawnflags" => flags = value.parse::<i32>().unwrap_or(0),
                "notfree" | "notq3a" => enabled &= value.parse::<i32>().unwrap_or(0) == 0,
                "gametype" => enabled &= value.is_empty() || includes_ffa(value),
                "!gametype" | "not_gametype" => enabled &= !includes_ffa(value),
                _ => {}
            }
        }
        if class == "worldspawn" {
            if !title.is_empty() {
                meta.name = title.chars().take(80).collect();
            }
            if let Some(g) = gravity.filter(|g| (1.0..=1e5).contains(g)) {
                objects.gravity = g;
            }
            continue;
        }
        if !enabled {
            continue;
        }
        let point = position(origin).ok();
        if class == "trigger_push"
            && !target.is_empty()
            && triggers.len() < 1024
            && let Some(i) = model
                .strip_prefix('*')
                .and_then(|n| n.parse::<usize>().ok())
                .filter(|&n| n > 0)
        {
            triggers.push((i, point.unwrap_or([0.; 3]), target.to_ascii_lowercase()));
        }
        let Some(p) = point else {
            continue;
        };
        if !targetname.is_empty() && targets.len() < 8192 {
            // Prefer a purpose-built aim point if a second entity uses the same name.
            let key = targetname.to_ascii_lowercase();
            if class == "target_position" {
                targets.insert(key, p);
            } else {
                targets.entry(key).or_insert(p);
            }
        }
        let class = class.to_ascii_lowercase();
        let start = matches!(
            class.as_str(),
            "info_player_start" | "info_player_deathmatch"
        );
        let team = matches!(
            class.as_str(),
            "team_ctf_redplayer"
                | "team_ctf_blueplayer"
                | "team_ctf_redspawn"
                | "team_ctf_bluespawn"
        );
        if start || team {
            let list = if start {
                &mut meta.spawns
            } else {
                &mut team_starts
            };
            if list.len() < 4096 {
                let yaw = angle
                    .parse::<f32>()
                    .ok()
                    .filter(|n| n.abs() < 1e7)
                    .unwrap_or(0.);
                list.push((p, yaw));
            }
        }
        let pickup = ["item_", "weapon_", "ammo_", "holdable_"]
            .iter()
            .any(|prefix| class.starts_with(prefix))
            && class != "item_botroam";
        if meta.markers.len() < 4096
            && (start || pickup || class.starts_with("team_") || class == "target_location")
        {
            meta.markers.push(p);
        }
        // Named pickups wait for a scripted activation. Team-only persistent
        // powerups carry the red/blue restriction in flag bits 1 and 2.
        let team_only = matches!(
            class.as_str(),
            "item_guard" | "item_scout" | "item_doubler" | "item_ammoregen"
        ) && flags & 6 != 0;
        if pickup && !team_only && targetname.is_empty() && objects.pickups.len() < 4096 {
            objects.pickups.push(Pickup {
                origin: p,
                class,
                count,
                wait: if wait == -1. || (0.0..=86400.).contains(&wait) {
                    wait
                } else {
                    0.
                },
                suspended: flags & 1 != 0,
            });
        }
    }
    if meta.spawns.is_empty() {
        meta.spawns = team_starts;
    }
    for (model, offset, id) in triggers {
        if let Some(&target) = targets.get(&id) {
            objects.pushes.push(Push {
                model,
                offset,
                target,
            });
        }
    }
    Ok((meta, objects))
}
