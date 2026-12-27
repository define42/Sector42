//! First-person movement on static boxes. Distances are meters and +Y is up.

use glam::Vec3;

const HZ: f64 = 120.0;
const DT: f32 = (1.0 / HZ) as f32;
const GRAVITY: f32 = 24.0;
const STEP: f32 = 0.35;
const SKIN: f32 = 0.0001;
const LOWER: Vec3 = Vec3::new(-0.3, 0.0, -0.3);
const UPPER: Vec3 = Vec3::new(0.3, 1.8, 0.3);

#[derive(Clone, Copy, Debug)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

#[derive(Clone, Debug)]
pub struct Player {
    /// Center of the player's footprint. Spawn outside the interiors of solids.
    pub feet: Vec3,
    speed_y: f32,
    ticks: f64,
    jump_held: bool,
    jump_queued: bool,
}

impl Player {
    pub fn new(feet: Vec3) -> Self {
        Self {
            feet,
            speed_y: 0.0,
            ticks: 0.0,
            jump_held: false,
            jump_queued: false,
        }
    }

    pub fn eye(&self) -> Vec3 {
        self.feet + Vec3::Y * 1.65
    }

    /// Advance by `dt` seconds. Pass a world-space movement intent and the
    /// current key states. A held jump must be released before jumping again.
    pub fn update(&mut self, dt: f32, wish: Vec3, sprint: bool, jump: bool, solids: &[Aabb]) {
        let movement = wish.with_y(0.0).clamp_length_max(1.0) * if sprint { 8.0 } else { 5.0 } * DT;
        self.jump_queued |= jump && !self.jump_held;
        self.jump_held = jump;
        // Don't try to catch up a whole suspended tab's worth of physics.
        self.ticks += f64::from(dt.clamp(0.0, 0.25)) * HZ;
        while self.ticks >= 1.0 {
            self.ticks -= 1.0;
            self.tick(movement, solids);
            self.jump_queued = false;
        }
    }

    fn tick(&mut self, movement: Vec3, solids: &[Aabb]) {
        let mut probe = self.feet;
        let grounded = self.speed_y <= 0.0 && sweep(&mut probe, 1, -SKIN, solids);
        if self.jump_queued && grounded {
            self.speed_y = (2.0 * GRAVITY * 1.2).sqrt();
        }

        let start = self.feet;
        if slide(&mut self.feet, movement, solids) && grounded && self.speed_y <= 0.0 {
            // Compare walking into the obstacle with walking over it. Sweeping
            // all three legs also checks for low ceilings along the step.
            let mut raised = start;
            sweep(&mut raised, 1, STEP + SKIN, solids);
            slide(&mut raised, movement, solids);
            let landed = sweep(&mut raised, 1, -STEP - 2.0 * SKIN, solids);
            if landed && raised.y > start.y && (raised - self.feet).dot(movement) > 0.0 {
                self.feet = raised;
            }
        }

        let dy = (self.speed_y - 0.5 * GRAVITY * DT) * DT;
        self.speed_y -= GRAVITY * DT;
        if sweep(&mut self.feet, 1, dy, solids) {
            self.speed_y = 0.0;
        }
    }
}

// Both axes must run so a blocked player can still slide along a wall.
fn slide(feet: &mut Vec3, movement: Vec3, solids: &[Aabb]) -> bool {
    let blocked_x = sweep(feet, 0, movement.x, solids);
    let blocked_z = sweep(feet, 2, movement.z, solids);
    blocked_x || blocked_z
}

/// Sweep a point against the boxes expanded by the player body. Stop at
/// the closest face, even when the box is thinner than one tick of travel.
fn sweep(feet: &mut Vec3, axis: usize, delta: f32, solids: &[Aabb]) -> bool {
    if delta == 0.0 {
        return false;
    }
    let a = (axis + 1) % 3;
    let b = (axis + 2) % 3;
    let origin = feet[axis];
    let mut end = origin + delta;
    let mut hit = false;
    for solid in solids {
        let min = solid.min - UPPER;
        let max = solid.max - LOWER;
        if feet[a] <= min[a] || feet[a] >= max[a] || feet[b] <= min[b] || feet[b] >= max[b] {
            continue;
        }
        if origin <= min[axis] && end >= min[axis] {
            end = min[axis];
            hit = true;
        } else if origin >= max[axis] && end <= max[axis] {
            end = max[axis];
            hit = true;
        }
    }
    feet[axis] = end;
    hit
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLOOR: Aabb = Aabb {
        min: Vec3::new(-10., -1., -10.),
        max: Vec3::new(10., 0., 10.),
    };

    fn ledge(height: f32) -> Aabb {
        Aabb {
            min: Vec3::new(1., 0., -5.),
            max: Vec3::new(6., height, 5.),
        }
    }

    #[test]
    fn thin_wall_stops_sprint_but_allows_sliding() {
        let mut player = Player::new(Vec3::ZERO);
        let mut wall = ledge(4.0);
        wall.max.x = 1.001;
        player.update(0.25, Vec3::X + Vec3::Z, true, false, &[FLOOR, wall]);
        assert_eq!(player.feet.x, 0.7);
        assert!((player.feet.z - 2f32.sqrt()).abs() < 0.001);
        assert_eq!(player.eye().y, 1.65);
    }

    #[test]
    fn step_needs_headroom_and_reachable_top() {
        let mut player = Player::new(Vec3::ZERO);
        let ceiling = Aabb {
            min: Vec3::new(0., 2., -5.),
            max: Vec3::new(6., 3., 5.),
        };
        for obstacles in [&[FLOOR, ledge(0.36)][..], &[FLOOR, ledge(STEP), ceiling]] {
            player.update(0.25, Vec3::X, false, false, obstacles);
            assert_eq!(player.feet, Vec3::X * 0.7);
        }
        player.update(0.25, Vec3::X, false, false, &[FLOOR, ledge(STEP)]);
        assert_eq!(player.feet.y, STEP);
        assert!(player.feet.x > 1.9);
    }

    #[test]
    fn jump_reaches_expected_height_and_requires_release() {
        let mut player = Player::new(Vec3::ZERO);
        let mut peak = 0.0_f32;
        for _ in 0..120 {
            player.update(DT, Vec3::ZERO, false, true, &[FLOOR]);
            peak = peak.max(player.feet.y);
        }
        assert!((peak - 1.2).abs() < 0.001);
        assert_eq!(player.feet, Vec3::ZERO);
    }

    #[test]
    fn cannot_jump_in_midair_or_through_a_ceiling() {
        let mut player = Player::new(Vec3::Y);
        player.update(0.1, Vec3::ZERO, false, true, &[FLOOR]);
        assert!(player.feet.y < 1.0);
        player.update(0.25, Vec3::ZERO, false, false, &[FLOOR]);
        let ceiling = Aabb {
            min: Vec3::new(-1., 2., -1.),
            max: Vec3::new(1., 3., 1.),
        };
        player.update(0.05, Vec3::ZERO, false, true, &[FLOOR, ceiling]);
        assert!(player.feet.y > 0.1 && player.feet.y <= 0.201);
    }

    #[test]
    fn brief_jump_tap_and_variable_frame_rates_produce_the_same_motion() {
        let mut a = Player::new(Vec3::ZERO);
        let mut b = a.clone();
        a.update(0.25, -Vec3::Z, false, true, &[FLOOR]);
        for i in 0..60 {
            b.update(DT / 2., -Vec3::Z, false, i == 0, &[FLOOR]);
        }
        assert!(a.feet.y > 1.0);
        assert_eq!(a.feet, b.feet);
    }
}
