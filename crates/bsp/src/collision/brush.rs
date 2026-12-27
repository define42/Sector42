//! IBSP46 collision. Each convex brush is the intersection of its inward
//! half-spaces. Expanding each face by the player's support distance lets
//! movement use the same segment clipper as a point ray.

use super::{BLOCKED, CLEAR, EPSILON, Point, SOLID, Trace};
use crate::{dot, int, point, range, records, scalar, section};
use std::ops::Range;

const PLAYER_MIN: Point = [-15., -15., -24.];
const PLAYER_MAX: Point = [15., 15., 32.];
const EMPTY: i32 = -1;
const WALL: i32 = 1;
const PLAYER_CLIP: i32 = 0x1_0000;
const LAVA: i32 = 8;
const SLIME: i32 = 16;
const WATER: i32 = 32;

#[derive(Clone, Debug)]
pub(super) struct Brushes {
    planes: Vec<Plane>,
    brushes: Vec<Brush>,
    index: Vec<Node>,
    pads: Vec<Pad>,
    pub(super) pickups: Vec<crate::Pickup>,
    pub(super) gravity: f32,
}

#[derive(Clone, Debug)]
struct Pad {
    brush: Brush,
    center: Point,
    offset: Point,
    velocity: Point,
}

#[derive(Clone, Debug)]
struct Plane {
    normal: Point,
    distance: f32,
    expanded: f32,
}

impl Plane {
    fn offset(&self, player: bool, p: Point) -> f32 {
        dot(self.normal, p) - if player { self.expanded } else { self.distance }
    }
}

#[derive(Clone, Debug)]
struct Brush {
    bounds: Bounds,
    flags: i32,
    sides: Range<usize>,
}

impl Brush {
    fn blocks(&self, player: bool) -> bool {
        self.flags & WALL != 0 || (player && self.flags & PLAYER_CLIP != 0)
    }
}

#[derive(Clone, Copy, Debug)]
struct Bounds {
    min: Point,
    max: Point,
}

impl Bounds {
    fn swept(player: bool, a: Point, b: Point) -> Self {
        Self {
            min: std::array::from_fn(|i| a[i].min(b[i]) + if player { PLAYER_MIN[i] } else { 0. }),
            max: std::array::from_fn(|i| a[i].max(b[i]) + if player { PLAYER_MAX[i] } else { 0. }),
        }
    }

    fn overlaps(&self, other: Self) -> bool {
        (0..3).all(|i| self.min[i] <= other.max[i] && self.max[i] >= other.min[i])
    }
}

// Median splits bound recursion depth independently of the input file.
// Nodes are stored in preorder so queries can skip a whole subtree at once.
#[derive(Clone, Debug)]
struct Node {
    bounds: Bounds,
    items: Range<usize>,
    after: usize,
}

fn index(nodes: &mut Vec<Node>, brushes: &mut [Brush], first: usize) {
    if brushes.is_empty() {
        return;
    }
    let mut bounds = brushes[0].bounds;
    for brush in &brushes[1..] {
        for i in 0..3 {
            bounds.min[i] = bounds.min[i].min(brush.bounds.min[i]);
            bounds.max[i] = bounds.max[i].max(brush.bounds.max[i]);
        }
    }
    let id = nodes.len();
    nodes.push(Node {
        bounds,
        items: first..first,
        after: 0,
    });
    if brushes.len() <= 8 {
        nodes[id].items.end += brushes.len();
    } else {
        let span = |i: usize| bounds.max[i] - bounds.min[i];
        let axis = (0..3).max_by(|&a, &b| span(a).total_cmp(&span(b))).unwrap();
        let center = |b: &Brush| b.bounds.min[axis] + b.bounds.max[axis];
        let mid = brushes.len() / 2;
        brushes.select_nth_unstable_by(mid, |a, b| center(a).total_cmp(&center(b)));
        let (left, right) = brushes.split_at_mut(mid);
        index(nodes, left, first);
        index(nodes, right, first + mid);
    }
    nodes[id].after = nodes.len();
}

impl Brushes {
    pub(super) fn pad_velocity(&self, origin: Point) -> Option<Point> {
        // Overlapping pads may point at different targets. Use the closest
        // model center to resolve a simultaneous touch deterministically.
        self.pads
            .iter()
            .filter_map(|pad| {
                let p = std::array::from_fn(|i| origin[i] - pad.offset[i]);
                let touch = pad.brush.bounds.overlaps(Bounds::swept(true, p, p))
                    && self.planes[pad.brush.sides.clone()]
                        .iter()
                        .all(|face| face.offset(true, p) <= 0.);
                touch.then(|| {
                    let d = std::array::from_fn(|i| p[i] - pad.center[i]);
                    (dot(d, d), pad.velocity)
                })
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, v)| v)
    }

    pub(super) fn blocks_players(&self) -> bool {
        self.brushes.iter().any(|brush| brush.blocks(true))
    }

    fn query(&self, bounds: Bounds, mut visit: impl FnMut(&Brush, &[Plane])) {
        let mut i = 0;
        while let Some(node) = self.index.get(i) {
            if !node.bounds.overlaps(bounds) {
                i = node.after;
                continue;
            }
            for b in &self.brushes[node.items.clone()] {
                if b.bounds.overlaps(bounds) {
                    visit(b, &self.planes[b.sides.clone()]);
                }
            }
            i += 1;
        }
    }

    pub(super) fn contents(&self, player: bool, p: Point) -> i32 {
        let mut result = EMPTY;
        self.query(Bounds::swept(player, p, p), |brush, planes| {
            if result == SOLID || !planes.iter().all(|face| face.offset(player, p) < 0.) {
                return;
            }
            if brush.blocks(player) {
                result = SOLID;
            } else if brush.flags & LAVA != 0 {
                result = -5;
            } else if brush.flags & SLIME != 0 {
                result = result.min(-4);
            } else if brush.flags & WATER != 0 {
                result = result.min(-3);
            }
        });
        result
    }

    pub(super) fn trace(&self, player: bool, start: Point, end: Point) -> Trace {
        let mut best = CLEAR;
        self.query(Bounds::swept(player, start, end), |brush, planes| {
            if !best.start_solid && brush.blocks(player) {
                let hit = clip(planes, player, start, end);
                if hit.start_solid || hit.fraction < best.fraction {
                    best = hit;
                }
            }
        });
        best
    }
}

fn clip(planes: &[Plane], player: bool, start: Point, end: Point) -> Trace {
    let mut enter = 0f32;
    let mut leave = 1f32;
    let mut hit = BLOCKED;
    for face in planes {
        let a = face.offset(player, start);
        let b = face.offset(player, end);
        if a >= 0. {
            // Contact alone is clear: allow horizontal motion on a floor.
            if b >= 0. {
                return CLEAR;
            }
            let t = a / (a - b);
            if t >= enter {
                enter = t;
                hit = Trace {
                    fraction: ((a - EPSILON) / (a - b)).max(0.),
                    normal: face.normal,
                    start_solid: false,
                };
            }
        } else if b >= 0. {
            leave = leave.min(a / (a - b));
        }
        if enter >= leave {
            return CLEAR;
        }
    }
    hit
}

fn span<'a, T>(data: &'a [T], record: &[u8], at: usize) -> Result<&'a [T], String> {
    data.get(int(record, at) as usize..)
        .and_then(|s| s.get(..int(record, at + 4) as usize))
        .ok_or_else(|| "Invalid IBSP brush range".into())
}

pub(super) fn decode(bytes: &[u8]) -> Result<(Brushes, crate::arena::Metadata), String> {
    let header = range(bytes, 0, 8 + 17 * 8)?;
    if !header.starts_with(b"IBSP") || int(header, 4) != 46 {
        return Err("Expected IBSP version 46".into());
    }
    let lump = |i: usize| section(bytes, header, 8 + i * 8);
    let textures = records::<72>(lump(1)?)?;
    let planes = records::<16>(lump(2)?)?;
    let models = records::<40>(lump(7)?)?;
    let model = models.first().ok_or("Missing IBSP world model")?;
    let all_brushes = records::<12>(lump(8)?)?;
    let brushes = span(all_brushes, model, 32)?;
    let sides = records::<8>(lump(9)?)?;
    if brushes.len() > 131_072 {
        return Err("Too many IBSP brushes".into());
    }
    let (meta, objects) = crate::arena::read(lump(0)?)?;
    let mut world = Brushes {
        planes: Vec::new(),
        brushes: Vec::new(),
        index: Vec::new(),
        pads: Vec::new(),
        pickups: objects.pickups,
        gravity: objects.gravity,
    };
    for brush in brushes {
        let texture = textures
            .get(int(brush, 8) as usize)
            .ok_or("Invalid IBSP brush shader")?;
        let flags = int(texture, 68);
        let faces = span(sides, brush, 0)?;
        if flags & (WALL | PLAYER_CLIP | WATER | SLIME | LAVA) == 0 || faces.is_empty() {
            continue;
        }
        if let Some(volume) = volume(&mut world.planes, planes, faces, flags)? {
            world.brushes.push(volume);
        }
    }
    index(&mut world.index, &mut world.brushes, 0);

    // Inline trigger models are separate from the solid world. Use their
    // authored bounds to aim, then test each convex piece for player contact.
    let mut pad_budget = 8192usize;
    for push in objects.pushes {
        let Some(model) = models.get(push.model) else {
            continue;
        };
        let min = point(model, 0);
        let max = point(model, 12);
        if !super::valid(min) || !super::valid(max) {
            continue;
        }
        let center: Point = std::array::from_fn(|i| (min[i] + max[i]) * 0.5);
        let delta: Point = std::array::from_fn(|i| push.target[i] - push.offset[i] - center[i]);
        // The target is the apex of a ballistic arc.
        if delta[2] <= 0. {
            continue;
        }
        let seconds = (2. * delta[2] / world.gravity).sqrt();
        let velocity = [
            delta[0] / seconds,
            delta[1] / seconds,
            world.gravity * seconds,
        ];
        if !super::valid(velocity) {
            continue;
        }
        let pieces = span(all_brushes, model, 32)?;
        pad_budget = pad_budget
            .checked_sub(pieces.len())
            .ok_or("Too many IBSP jump pad brushes")?;
        for piece in pieces {
            let faces = span(sides, piece, 0)?;
            if !faces.is_empty()
                && let Some(brush) = volume(&mut world.planes, planes, faces, 0)?
            {
                world.pads.push(Pad {
                    brush,
                    center,
                    offset: push.offset,
                    velocity,
                });
            }
        }
    }
    Ok((world, meta))
}

fn volume(
    storage: &mut Vec<Plane>,
    planes: &[[u8; 16]],
    faces: &[[u8; 8]],
    flags: i32,
) -> Result<Option<Brush>, String> {
    // References may alias. Cap the expanded face count before allocation.
    if faces.len() > 1024 || storage.len() + faces.len() > 1_048_576 {
        return Err("Too many IBSP collision planes".into());
    }
    let first = storage.len();
    let mut bounds = Bounds {
        min: [f32::NEG_INFINITY; 3],
        max: [f32::INFINITY; 3],
    };
    for face in faces {
        let plane = planes
            .get(int(face, 0) as usize)
            .ok_or("Invalid IBSP brush plane")?;
        let n = point(plane, 0);
        let d = scalar(plane, 12);
        let length = dot(n, n).sqrt();
        if !(0.99..=1.01).contains(&length) || !d.is_finite() || d.abs() > 1e7 {
            return Err("Invalid IBSP plane equation".into());
        }
        let normal = n.map(|v| v / length);
        let distance = d / length;
        let corner = std::array::from_fn(|i| {
            if normal[i] < 0. {
                PLAYER_MAX[i]
            } else {
                PLAYER_MIN[i]
            }
        });
        storage.push(Plane {
            normal,
            distance,
            expanded: distance - dot(normal, corner),
        });

        // Compiled brushes carry six axial planes, including bevels.
        for axis in 0..3 {
            if normal[(axis + 1) % 3] != 0. || normal[(axis + 2) % 3] != 0. {
                continue;
            }
            if normal[axis] > 0. {
                bounds.max[axis] = bounds.max[axis].min(distance);
            } else {
                bounds.min[axis] = bounds.min[axis].max(-distance);
            }
        }
    }
    if !super::valid(bounds.min) || !super::valid(bounds.max) {
        return Err("Missing or invalid axial IBSP brush bounds".into());
    }
    // Some compilers emit redundant bevels with contradictory axial
    // planes (e.g. oa_thor). Their intersection is empty.
    if (0..3).any(|axis| bounds.min[axis] > bounds.max[axis]) {
        storage.truncate(first);
        return Ok(None);
    }
    Ok(Some(Brush {
        bounds,
        flags,
        sides: first..storage.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Hulls;

    // Equal boxes along X, with solid tops at z=0. Only collision lumps exist.
    fn fixture(flags: &[i32]) -> Vec<u8> {
        let mut lumps = [const { Vec::new() }; 17];
        lumps[7].resize(36, 0);
        lumps[7].extend((flags.len() as i32).to_le_bytes());
        for (i, flag) in flags.iter().enumerate() {
            lumps[1].extend([0; 68]);
            lumps[1].extend(flag.to_le_bytes());
            let i = i as i32;
            lumps[8].extend([i * 6, 6, i].into_iter().flat_map(i32::to_le_bytes));
            let x = 128. * i as f32;
            for (j, d) in [24. + x, 24. - x, 24., 24., 0., 32.]
                .into_iter()
                .enumerate()
            {
                let mut plane = [0., 0., 0., d];
                plane[j / 2] = if j % 2 == 0 { 1. } else { -1. };
                lumps[2].extend(plane.into_iter().flat_map(f32::to_le_bytes));
                lumps[9].extend((i * 6 + j as i32).to_le_bytes());
                lumps[9].extend(i.to_le_bytes());
            }
        }
        let mut file = b"IBSP".to_vec();
        file.extend(46i32.to_le_bytes());
        let mut offset = 8 + 17 * 8;
        for data in &lumps {
            file.extend((offset as i32).to_le_bytes());
            file.extend((data.len() as i32).to_le_bytes());
            offset += data.len();
        }
        file.extend(lumps.into_iter().flatten());
        file
    }

    #[test]
    fn sweeps_an_asymmetric_player_box_without_snagging_on_floor() {
        let h = Hulls::from_ibsp(&fixture(&[WALL])).unwrap();
        let top = h.trace(true, [0., 0., 64.], [0., 0., -64.]);
        assert_eq!(top.normal, [0., 0., 1.]);
        assert_eq!(64. - top.fraction * 128., 24. + EPSILON);
        let bottom = h.trace(true, [0., 0., -128.], [0., 0., 0.]);
        assert_eq!(bottom.normal, [0., 0., -1.]);
        assert_eq!(-128. + bottom.fraction * 128., -64. - EPSILON);
        let wall = h.trace(true, [-64., 0., 0.], [0., 0., 0.]);
        assert_eq!(-64. + wall.fraction * 64., -39. - EPSILON);
        assert!(h.trace(true, [0., 0., 23.], [0., 0., 64.]).start_solid);
        assert_eq!(h.trace(true, [0., 0., 24.], [50., 0., 24.]).fraction, 1.);
    }

    #[test]
    fn player_clip_filters_rays_and_liquids_are_nonblocking() {
        assert!(
            !Hulls::from_ibsp(&fixture(&[WATER]))
                .unwrap()
                .blocks_players()
        );
        let h = Hulls::from_ibsp(&fixture(&[PLAYER_CLIP, WATER, SLIME, LAVA])).unwrap();
        assert!(h.blocks_players());
        assert_eq!(h.contents(false, [0., 0., 0.]), EMPTY);
        assert_eq!(h.contents(true, [0., 0., 0.]), SOLID);
        let a = [-64., 0., -16.];
        let b = [512., 0., -16.];
        assert_eq!(h.trace(false, a, b).fraction, 1.);
        assert!(h.trace(true, a, b).fraction < 0.05);
        assert_eq!(h.trace(true, [64., 0., -16.], b).fraction, 1.);
        for (x, expected) in [(128., -3), (256., -4), (384., -5)] {
            assert_eq!(h.contents(false, [x, 0., -16.]), expected);
        }
    }

    #[test]
    fn nearest_brush_wins_across_index_branches() {
        let h = Hulls::from_ibsp(&fixture(&[WALL; 32])).unwrap();
        let hit = h.trace(false, [4096., 0., -16.], [0., 0., -16.]);
        assert_eq!(hit.normal, [1., 0., 0.]);
        assert_eq!(4096. * (1. - hit.fraction), 31. * 128. + 24. + EPSILON);
        assert_eq!(h.contents(false, [12. * 128., 0., -16.]), SOLID);
        assert_eq!(h.contents(false, [12.5 * 128., 0., -16.]), EMPTY);
    }

    #[test]
    fn rejects_truncated_lumps_bad_indices_and_nonfinite_planes() {
        let file = fixture(&[WALL]);
        for n in 0..file.len() {
            assert!(Hulls::from_ibsp(&file[..n]).is_err());
        }
        for (lump, value) in [(2, f32::NAN.to_bits() as i32), (7, -1), (8, -1), (9, 6)] {
            let at = int(&file, 8 + 8 * lump) as usize + if lump == 7 { 32 } else { 0 };
            let mut bad = file.clone();
            bad[at..at + 4].copy_from_slice(&value.to_le_bytes());
            assert!(Hulls::from_ibsp(&bad).is_err());
        }
    }

    fn append_lump(bytes: &mut Vec<u8>, id: usize, data: &[u8]) {
        let start = bytes.len() as i32;
        let field = 8 + id * 8;
        bytes[field..field + 4].copy_from_slice(&start.to_le_bytes());
        bytes[field + 4..field + 8].copy_from_slice(&(data.len() as i32).to_le_bytes());
        bytes.extend_from_slice(data);
    }

    #[test]
    fn inline_push_volume_uses_expanded_box_and_targets_the_apex() {
        let mut bytes = fixture(&[0]);
        // Move the existing brush from the world into a trigger submodel.
        let mut models = vec![0; 40];
        models.extend(
            [-24f32, -24., -32., 24., 24., 0.]
                .into_iter()
                .flat_map(f32::to_le_bytes),
        );
        models.extend([0i32, 0, 0, 1].into_iter().flat_map(i32::to_le_bytes));
        append_lump(&mut bytes, 7, &models);
        append_lump(
            &mut bytes,
            0,
            br#"
            { "classname" "worldspawn" "gravity" "400" }
            { "classname" "trigger_push" "model" "*1" "origin" "128 0 0" "target" "Up" }
            { "classname" "target_push" "targetname" "up" "origin" "0 0 22" }
            { "classname" "target_position" "targetname" "up" "origin" "328 100 184" }
        "#,
        );
        let h = Hulls::from_ibsp(&bytes).unwrap();
        assert!(h.is_arena());
        assert_eq!(h.gravity(), 400.);
        assert!(!h.blocks_players());
        let velocity = Some([200., 100., 400.]);
        assert_eq!(h.pad_velocity([128., 0., -16.]), velocity);
        assert_eq!(h.pad_velocity([166., 0., 23.]), velocity);
        assert_eq!(h.pad_velocity([168., 0., 23.]), None);
        assert_eq!(h.pad_velocity([128., 0., 25.]), None);
        assert_eq!(h.pad_velocity([0.; 3]), None);
        assert_eq!(h.pad_velocity([f32::NAN; 3]), None);
    }

    #[test]
    fn only_autonomous_free_for_all_pickups_are_spawned() {
        let mut bytes = fixture(&[]);
        append_lump(&mut bytes,0,br#"
            { "classname" "worldspawn" "gravity" "NaN" }
            { "classname" "AMMO_CELLS" "origin" "8 4 2" "gametype" "team, ffa" "count" "50" "wait" "-1" "spawnflags" "1" }
            { "classname" "item_health" "origin" "1 2 3" "notteam" "1" }
            { "classname" "weapon_x" "origin" "0 0 0" "gametype" "ctf team" }
            { "classname" "item_botroam" "origin" "1 2 3" }
            { "classname" "item_quad" "origin" "0 0 0" "notfree" "1" }
            { "classname" "item_quad" "origin" "0 0 0" "!gametype" "ffa" }
            { "classname" "item_quad" "origin" "0 0 0" "targetname" "scripted" }
            { "classname" "item_scout" "origin" "0 0 0" "spawnflags" "2" }
            { "classname" "weapon_y" "origin" "NaN 0 0" }
        "#);
        let h = Hulls::from_ibsp(&bytes).unwrap();
        assert_eq!(h.gravity(), 800.);
        let items = h.pickups();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].class, "ammo_cells");
        assert_eq!(items[0].origin, [8., 4., 2.]);
        assert_eq!(items[0].count, 50);
        assert_eq!(items[0].wait, -1.);
        assert!(items[0].suspended);
        assert_eq!(items[1].class, "item_health");
        assert_eq!(
            (items[1].count, items[1].wait, items[1].suspended),
            (0, 0., false)
        );
    }
}
