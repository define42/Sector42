//! Area Awareness System v5. The AAS has its own point-location BSP with
//! negative area leaves. Its directed links carry departure and arrival points
//! for the player's collision origin in map units, not for the camera.
use crate::walk::{raw, world};
use glam::Vec3;
use std::{cmp::Reverse, collections::BinaryHeap, ops::Range};

const EYE: Vec3 = Vec3::new(0., 0., 22.);
const INVALID: &str = "Invalid AAS navigation data";

pub struct Navigation {
    nodes: Vec<Node>,
    areas: Vec<Area>,
    links: Vec<Link>,
}

struct Node {
    normal: Vec3,
    distance: f32,
    children: [i32; 2],
}

struct Area {
    exits: Range<usize>,
    usable: bool,
    grounded: bool,
}

struct Link {
    to: usize,
    start: Vec3,
    end: Vec3,
    time: u32,
    jump: bool,
}

fn int(record: &[u8], offset: usize) -> i32 {
    i32::from_le_bytes(record[offset..offset + 4].try_into().unwrap())
}

fn scalar(record: &[u8], offset: usize) -> Result<f32, String> {
    let value = f32::from_bits(int(record, offset) as u32);
    (value.abs() <= 1e7)
        .then_some(value)
        .ok_or_else(|| INVALID.into())
}

fn point(record: &[u8], offset: usize) -> Result<Vec3, String> {
    Ok(Vec3::new(
        scalar(record, offset)?,
        scalar(record, offset + 4)?,
        scalar(record, offset + 8)?,
    ))
}

fn lump<'a, const N: usize>(
    data: &'a [u8],
    header: &[u8; 124],
    id: usize,
    limit: usize,
) -> Result<&'a [[u8; N]], String> {
    let start = int(header, 12 + id * 8) as usize;
    let len = int(header, 16 + id * 8) as usize;
    let bytes = data
        .get(start..)
        .and_then(|s| s.get(..len))
        .ok_or(INVALID)?;
    let (records, tail) = bytes.as_chunks::<N>();
    if start < header.len() || !tail.is_empty() || records.len() > limit {
        return Err(INVALID.into());
    }
    Ok(records)
}

impl Navigation {
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let mut header = *bytes.first_chunk::<124>().ok_or(INVALID)?;
        if &header[..4] != b"EAAS" || int(&header, 4) != 5 {
            return Err("Expected EAAS version 5".into());
        }
        // Version 5 masks only the checksum and the 14 lump descriptors.
        for (i, b) in header[8..].iter_mut().enumerate() {
            *b ^= (i * 119) as u8;
        }
        let planes = lump::<20>(bytes, &header, 2, 131072)?;
        let bounds = lump::<48>(bytes, &header, 7, 65536)?;
        let settings = lump::<28>(bytes, &header, 8, 65536)?;
        let edges = lump::<44>(bytes, &header, 9, 262144)?;
        let tree = lump::<12>(bytes, &header, 10, 262144)?;
        if bounds.len() != settings.len() || settings.len() < 2 || tree.len() < 2 {
            return Err(INVALID.into());
        }
        let mut nodes = Vec::with_capacity(tree.len());
        for (i, record) in tree.iter().enumerate() {
            let plane = planes.get(int(record, 0) as usize).ok_or(INVALID)?;
            let children = [int(record, 4), int(record, 8)];
            // Nodes follow their parents. Zero denotes solid space.
            for child in children {
                if child <= -(settings.len() as i32)
                    || child >= tree.len() as i32
                    || (child > 0 && child as usize <= i)
                {
                    return Err(INVALID.into());
                }
            }
            nodes.push(Node {
                normal: point(plane, 0)?,
                distance: scalar(plane, 12)?,
                children,
            });
        }
        let mut areas = Vec::with_capacity(settings.len());
        let mut links = Vec::with_capacity(edges.len());
        let mut remaining = edges.len();
        for record in settings {
            let count = int(record, 20) as usize;
            let first = int(record, 24) as usize;
            // Do not repeatedly expand overlapping spans from a malformed file.
            remaining = remaining.checked_sub(count).ok_or(INVALID)?;
            let span = edges
                .get(first..)
                .and_then(|s| s.get(..count))
                .ok_or(INVALID)?;
            let base = links.len();
            for edge in span {
                let to = int(edge, 0) as usize;
                if to == 0 || to >= settings.len() {
                    return Err(INVALID.into());
                }
                // Walk, barrier jump, jump, walk off ledge, swim, water jump
                // and jump pad. Exclude teleports, scripted lifts and weapon tricks.
                let mode = int(edge, 36);
                if !matches!(mode, 2 | 4 | 5 | 7 | 8 | 9 | 18) {
                    continue;
                }
                let time = u16::from_le_bytes([edge[40], edge[41]]);
                links.push(Link {
                    to,
                    start: point(edge, 12)?,
                    end: point(edge, 24)?,
                    time: u32::from(time.max(1)),
                    jump: matches!(mode, 4 | 5 | 9),
                });
            }
            let contents = int(record, 0);
            let standing = int(record, 8) & 2 != 0;
            areas.push(Area {
                exits: base..links.len(),
                // Lava, slime, teleporter volumes and crouch-only passages.
                usable: standing && contents & (2 | 4 | 64) == 0,
                grounded: int(record, 4) & 1 != 0,
            });
        }
        Ok(Self {
            nodes,
            areas,
            links,
        })
    }

    fn area(&self, origin: Vec3) -> Option<usize> {
        // Bias off the floor plane and look below airborne players.
        for height in [1., 5., -8., -24., -48., -80.] {
            let query = origin + Vec3::Z * height;
            let mut index = 1;
            for _ in 0..256 {
                if index <= 0 {
                    break;
                }
                let node = &self.nodes[index as usize];
                index = node.children[usize::from(query.dot(node.normal) <= node.distance)];
            }
            if index < 0 {
                let id = (-index) as usize;
                let area = &self.areas[id];
                if area.usable && (area.grounded || !area.exits.is_empty()) {
                    return Some(id);
                }
            }
        }
        None
    }

    /// The next waypoint is an eye position. Only request a jump within a
    /// short run-up of the takeoff point. Pads trigger through normal movement.
    pub fn next(&self, start: Vec3, goal: Vec3) -> Option<(Vec3, bool)> {
        let origin = Vec3::from_array(raw(start)) - EYE;
        let destination = Vec3::from_array(raw(goal)) - EYE;
        if !origin.is_finite() || !destination.is_finite() {
            return None;
        }
        let from = self.area(origin)?;
        let to = self.area(destination)?;
        if from == to {
            return Some((goal, false));
        }

        // Dijkstra over directed areas. Link times are in hundredths of a
        // second. Also charge for crossing the current area at 320 units/s.
        let mut cost = vec![u32::MAX; self.areas.len()];
        cost[from] = 0;
        let mut queue = BinaryHeap::new();
        queue.push(Reverse((0u32, from, None, None)));
        while let Some(Reverse((time, here, first, last))) = queue.pop() {
            if time != cost[here] {
                continue;
            }
            if here == to {
                let link: &Link = &self.links[first?];
                let approach = (link.start - origin).with_z(0.);
                let close = approach.length() < if link.jump { 24. } else { 14. };
                let mut point = if close { link.end } else { link.start };
                // A vertical walk-off may store identical horizontal start
                // and end points. Carry the approach direction over the lip.
                if close
                    && link.start.z - link.end.z > 18.
                    && (link.end - link.start).with_z(0.).length_squared() < 1.
                {
                    point += approach.normalize_or_zero() * 6.;
                }
                return Some((world((point + EYE).to_array()), close && link.jump));
            }
            let arrival = last.map_or(origin, |i: usize| self.links[i].end);
            for i in self.areas[here].exits.clone() {
                let link = &self.links[i];
                if !self.areas[link.to].usable {
                    continue;
                }
                let travel = (arrival.distance(link.start) / 3.2) as u32;
                let new_cost = time.saturating_add(link.time + travel);
                if new_cost < cost[link.to] {
                    cost[link.to] = new_cost;
                    queue.push(Reverse((new_cost, link.to, first.or(Some(i)), Some(i))));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        fn set(record: &mut [u8], at: usize, n: i32) {
            record[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
        let mut bytes = vec![0; 124];
        bytes[..4].copy_from_slice(b"EAAS");
        set(&mut bytes, 4, 5);
        let mut add = |id: usize, len| {
            let at = bytes.len();
            set(&mut bytes, 12 + id * 8, at as i32);
            set(&mut bytes, 16 + id * 8, len as i32);
            bytes.resize(at + len, 0);
            at
        };
        let planes = add(2, 2 * 20);
        add(7, 4 * 48);
        let settings = add(8, 4 * 28);
        let links = add(9, 4 * 44);
        let nodes = add(10, 3 * 12);
        // Three adjacent spaces: X <= 0, 0 < X <= 100 and X > 100.
        set(&mut bytes, planes, 1f32.to_bits() as i32);
        set(&mut bytes, planes + 20, 1f32.to_bits() as i32);
        set(&mut bytes, planes + 32, 100f32.to_bits() as i32);
        set(&mut bytes, nodes + 16, 2);
        set(&mut bytes, nodes + 20, -1);
        set(&mut bytes, nodes + 24, 1);
        set(&mut bytes, nodes + 28, -3);
        set(&mut bytes, nodes + 32, -2);
        for (area, count, first) in [(1, 2, 0), (2, 1, 2), (3, 1, 3)] {
            let base = settings + area * 28;
            set(&mut bytes, base + 8, 6);
            set(&mut bytes, base + 20, count);
            set(&mut bytes, base + 24, first);
        }
        for (i, (dest, mode, x, y)) in [
            (3, 10, -10f32, 150f32), // Unavailable teleport shortcut.
            (2, 5, -4., 48.),
            (3, 18, 98., 120.),
            (2, 2, 101., 94.),
        ]
        .into_iter()
        .enumerate()
        {
            let base = links + i * 44;
            set(&mut bytes, base, dest);
            set(&mut bytes, base + 12, x.to_bits() as i32);
            set(&mut bytes, base + 24, y.to_bits() as i32);
            set(&mut bytes, base + 36, mode);
            set(&mut bytes, base + 40, 10);
        }
        for (i, b) in bytes[8..124].iter_mut().enumerate() {
            *b ^= (i * 119) as u8;
        }
        bytes
    }

    #[test]
    fn approach_then_jump_and_use_directed_pad() {
        let nav = Navigation::parse(&fixture()).unwrap();
        let eye = |x| world([x, 0., 22.]);
        assert_eq!(nav.next(eye(-50.), eye(150.)), Some((eye(-4.), false)));
        assert_eq!(nav.next(eye(-9.), eye(150.)), Some((eye(48.), true)));
        assert_eq!(nav.next(eye(96.), eye(150.)), Some((eye(120.), false)));
        assert_eq!(nav.next(eye(150.), eye(-50.)), None);
    }

    #[test]
    fn truncation_and_cyclic_tree_are_invalid() {
        let mut data = fixture();
        for n in 0..data.len() {
            assert!(Navigation::parse(&data[..n]).is_err());
        }
        let end = data.len();
        data[end - 8..end - 4].copy_from_slice(&1i32.to_le_bytes());
        assert!(Navigation::parse(&data).is_err());
    }

    #[test]
    #[ignore = "set SECTOR42_ARENAS to a directory of unpacked .aas files"]
    fn local_routes() {
        let dir = std::env::var("SECTOR42_ARENAS").unwrap();
        let mut count = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path
                .extension()
                .is_none_or(|s| !s.eq_ignore_ascii_case("aas"))
            {
                continue;
            }
            let nav = Navigation::parse(&std::fs::read(&path).unwrap())
                .unwrap_or_else(|e| panic!("{path:?}: {e}"));
            let eye = |p: Vec3| world((p + EYE).to_array());
            let found = nav.links.iter().any(|l| {
                let (Some(a), Some(b)) = (nav.area(l.start), nav.area(l.end)) else {
                    return false;
                };
                a != b
                    && nav
                        .next(eye(l.start), eye(l.end))
                        .is_some_and(|(p, _)| p.is_finite())
            });
            assert!(found, "no traversable link in {path:?}");
            count += 1;
        }
        assert!(count > 0);
        eprintln!("Verified at least one cross-area route on {count} maps");
    }
}
