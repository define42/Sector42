//! Static world collision using BSP29/BSP2 clip trees or IBSP46 brushes.

mod brush;

use crate::{dot, int, point, records, scalar, short};

type Point = [f32; 3];
const SOLID: i32 = -2;
const EPSILON: f32 = 1.0 / 32.0;

#[derive(Clone, Debug)]
pub struct Hulls(World);

#[derive(Clone, Debug)]
enum World {
    /// Ray tree followed by the expanded player tree.
    Trees([Tree; 2]),
    Brushes(brush::Brushes),
}

#[derive(Clone, Debug)]
struct Tree {
    root: i32,
    nodes: Vec<Node>,
}

#[derive(Clone, Debug)]
struct Node {
    normal: Point,
    distance: f32,
    children: [i32; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct Trace {
    /// Segment fraction up to impact, or 1 for unobstructed travel.
    pub fraction: f32,
    /// Surface normal toward the starting side, zero if no surface was hit.
    pub normal: Point,
    pub start_solid: bool,
}

const BLOCKED: Trace = Trace {
    fraction: 0.,
    normal: [0.; 3],
    start_solid: true,
};
const CLEAR: Trace = Trace {
    fraction: 1.,
    normal: [0.; 3],
    start_solid: false,
};

fn valid(p: Point) -> bool {
    p.into_iter().all(|v| v.abs() <= 1e7)
}

impl Hulls {
    /// Decode static convex brushes belonging to the IBSP46 world model.
    pub fn from_ibsp(bytes: &[u8]) -> Result<Self, String> {
        Ok(Self::arena_level(bytes)?.0)
    }

    pub(crate) fn arena_level(bytes: &[u8]) -> Result<(Self, crate::arena::Metadata), String> {
        let (world, meta) = brush::decode(bytes)?;
        Ok((Self(World::Brushes(world)), meta))
    }

    pub fn is_arena(&self) -> bool {
        matches!(self.0, World::Brushes(_))
    }

    /// Downward acceleration magnitude in map units per second squared.
    pub fn gravity(&self) -> f32 {
        match &self.0 {
            World::Brushes(world) => world.gravity,
            World::Trees(_) => crate::arena::DEFAULT_GRAVITY,
        }
    }

    pub fn pickups(&self) -> &[crate::Pickup] {
        match &self.0 {
            World::Brushes(world) => &world.pickups,
            World::Trees(_) => &[],
        }
    }

    /// Launch vector for a player overlapping a jump pad, in raw map units.
    pub fn pad_velocity(&self, origin: Point) -> Option<Point> {
        match &self.0 {
            World::Brushes(world) if valid(origin) => world.pad_velocity(origin),
            _ => None,
        }
    }

    pub fn blocks_players(&self) -> bool {
        match &self.0 {
            World::Trees(_) => true,
            World::Brushes(world) => world.blocks_players(),
        }
    }

    /// Use the expanded player hull for movement, or the point hull for rays.
    /// Returns BSP contents (-1 empty, -2 solid, -3 water, -4 slime, -5 lava).
    pub fn contents(&self, player: bool, point: Point) -> i32 {
        if !valid(point) {
            return SOLID;
        }
        let tree = match &self.0 {
            World::Trees(trees) => &trees[usize::from(player)],
            World::Brushes(world) => return world.contents(player, point),
        };
        let mut i = tree.root;
        while i >= 0 {
            let node = &tree.nodes[i as usize];
            i = node.children[usize::from(dot(node.normal, point) < node.distance)];
        }
        i
    }

    /// Find the first solid interval along the segment, retaining a 1/32-unit
    /// clearance along the contact normal. Coordinates are raw BSP units.
    pub fn trace(&self, player: bool, start: Point, end: Point) -> Trace {
        if !valid(start) || !valid(end) {
            return BLOCKED;
        }
        let tree = match &self.0 {
            World::Trees(trees) => &trees[usize::from(player)],
            World::Brushes(world) => return world.trace(player, start, end),
        };
        tree.intersect(tree.root, [start, end], 0., 1., BLOCKED)
            .unwrap_or(CLEAR)
    }
}

impl Tree {
    // Split the original segment into intervals and visit the nearer one
    // first. The last plane crossed gives the impact normal for each leaf.
    fn intersect(
        &self,
        index: i32,
        ray: [Point; 2],
        lo: f32,
        hi: f32,
        entry: Trace,
    ) -> Option<Trace> {
        if index < 0 {
            return (index == SOLID).then_some(entry);
        }
        let n = &self.nodes[index as usize];
        let [a, b] = ray.map(|p| dot(n.normal, p) - n.distance);
        let back = |t: f32| a * (1. - t) + b * t < 0.;
        let first = usize::from(back(lo));
        if first == usize::from(back(hi)) {
            return self.intersect(n.children[first], ray, lo, hi, entry);
        }
        let split = (a / (a - b)).clamp(lo, hi);
        if let Some(hit) = self.intersect(n.children[first], ray, lo, split, entry) {
            return Some(hit);
        }
        let crossing = Trace {
            fraction: (split - EPSILON / (a - b).abs()).max(0.),
            normal: if first == 0 {
                n.normal
            } else {
                n.normal.map(|x| -x)
            },
            start_solid: false,
        };
        self.intersect(n.children[first ^ 1], ray, split, hi, crossing)
    }

    // Reject invalid indices, cycles, and pathological DAGs before running
    // any unchecked traversal. Bounding expanded size also bounds trace cost.
    fn validate(&self, i: i32, depth: usize, budget: &mut usize) -> Result<(), String> {
        if i < 0 {
            return if i >= -32 {
                Ok(())
            } else {
                Err("Invalid hull contents".into())
            };
        }
        if depth >= 128 || *budget == 0 {
            return Err("Cyclic or excessive collision tree".into());
        }
        *budget -= 1;
        let node = self
            .nodes
            .get(i as usize)
            .ok_or("Invalid collision child")?;
        for child in node.children {
            self.validate(child, depth + 1, budget)?;
        }
        Ok(())
    }
}

pub(super) fn decode<const NODE: usize, const CLIP: usize, const LEAF: usize>(
    lumps: &[&[u8]; 15],
) -> Result<Option<Hulls>, String> {
    let model = records::<64>(lumps[14])?
        .first()
        .ok_or("Missing world model")?;
    let planes = records::<20>(lumps[1])?;
    let nodes = records::<NODE>(lumps[5])?;
    let clips = records::<CLIP>(lumps[9])?;
    let leaves = records::<LEAF>(lumps[10])?;
    let ray_root = int(model, 36);
    let player_root = int(model, 40);
    if nodes.is_empty() || clips.is_empty() || leaves.is_empty() || ray_root < 0 || player_root < 0
    {
        return Ok(None);
    }
    let limit = if CLIP == 12 { 524_288 } else { 65_536 };
    if nodes.len() > limit || clips.len() > limit || leaves.len() > limit {
        return Err("Collision tree too large".into());
    }
    let node = |record: &[u8], player: bool| -> Result<Node, String> {
        let plane = planes
            .get(int(record, 0) as usize)
            .ok_or("Invalid collision plane")?;
        let normal = point(plane, 0);
        let distance = scalar(plane, 12);
        if !(0.99..=1.01).contains(&dot(normal, normal))
            || !distance.is_finite()
            || distance.abs() > 1e7
        {
            return Err("Invalid collision plane equation".into());
        }
        let child = |side: usize| -> Result<i32, String> {
            let raw = if CLIP == 12 {
                int(record, 4 + 4 * side)
            } else {
                let index = short(record, 4 + 2 * side);
                let count = if player { clips.len() } else { nodes.len() };
                if index < count {
                    index as i32
                } else {
                    index as i16 as i32
                }
            };
            // Negative clipnode children are contents. Negative render node
            // children instead store a one's-complement leaf index.
            if player || raw >= 0 {
                return Ok(raw);
            }
            let leaf = leaves
                .get((!raw) as usize)
                .ok_or("Invalid collision leaf")?;
            let contents = int(leaf, 0);
            if contents >= 0 {
                return Err("Invalid leaf contents".into());
            }
            Ok(contents)
        };
        Ok(Node {
            normal,
            distance,
            children: [child(0)?, child(1)?],
        })
    };
    let ray = Tree {
        root: ray_root,
        nodes: nodes
            .iter()
            .map(|n| node(n, false))
            .collect::<Result<_, _>>()?,
    };
    let player = Tree {
        root: player_root,
        nodes: clips
            .iter()
            .map(|n| node(n, true))
            .collect::<Result<_, _>>()?,
    };
    for tree in [&ray, &player] {
        let mut budget = 262_144;
        tree.validate(tree.root, 0, &mut budget)?;
    }
    Ok(Some(Hulls(World::Trees([ray, player]))))
}
