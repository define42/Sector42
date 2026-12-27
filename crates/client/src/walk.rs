//! First-person motion using the map's pre-expanded player collision hull.
//! Keep the integrator in BSP units so that sweeps need no axis conversions.
use glam::{Vec3, vec3};
use sector42_bsp::Hulls;

const DT: f32 = 1. / 120.;
const STEP: f32 = 18.;
const GROUND: f32 = 0.7;
const GRAVITY: f32 = 800.;

pub fn raw(p: Vec3) -> [f32; 3] {
    [-p.z * 32., -p.x * 32., p.y * 32.]
}

pub fn world([x, y, z]: [f32; 3]) -> Vec3 {
    vec3(-y, z, -x) / 32.
}

#[derive(Clone, Copy)]
struct ArenaStep {
    gravity: f32,
    pad: Option<[f32; 3]>,
}

pub struct Walker {
    origin: Vec3,
    velocity: Vec3,
    on_pad: bool,
    pub haste: bool,
    pad_launch: bool,
    ticks: f64,
    jump_held: bool,
    jump_queued: bool,
    swimming: bool,
}

impl Walker {
    pub fn new(spawn: Vec3) -> Self {
        Self {
            origin: Vec3::from_array(raw(spawn)),
            velocity: Vec3::ZERO,
            on_pad: false,
            haste: false,
            pad_launch: false,
            ticks: 0.,
            jump_held: false,
            jump_queued: false,
            swimming: false,
        }
    }

    pub fn eye(&self) -> Vec3 {
        world((self.origin + Vec3::Z * 22.).to_array())
    }

    pub fn take_pad_launch(&mut self) -> bool {
        std::mem::take(&mut self.pad_launch)
    }

    /// Shift walks in IBSP arenas and sprints on legacy maps.
    pub fn update(&mut self, dt: f32, wish: Vec3, shift: bool, jump: bool, hulls: &Hulls) {
        // Some starts lie exactly on a clip plane whose solid side includes it.
        if hulls.contents(true, self.origin.to_array()) == -2 {
            for lift in [0.125, 1., 2., 4., 8., 16., 24.125] {
                let raised = self.origin + Vec3::Z * lift;
                if hulls.contents(true, raised.to_array()) != -2 {
                    self.origin = raised;
                    break;
                }
            }
        }
        let wish = vec3(-wish.z, -wish.x, 0.).clamp_length_max(1.);
        self.jump_queued |= jump && !self.jump_held;
        self.jump_held = jump;
        self.ticks += f64::from(dt.clamp(0., 0.25)) * 120.;
        while self.ticks >= 1. {
            self.ticks -= 1.;
            // Liquid is sampled at the waist using the point hull.
            let wet = matches!(hulls.contents(false, self.origin.to_array()), -5..=-3);
            let arena = hulls.is_arena().then(|| ArenaStep {
                gravity: hulls.gravity(),
                pad: hulls.pad_velocity(self.origin.to_array()),
            });
            self.tick(wish, shift, wet, arena, &|p, d| {
                let tr = hulls.trace(true, p.to_array(), (p + d).to_array());
                if tr.start_solid {
                    Hit {
                        end: p,
                        normal: Vec3::ZERO,
                        fraction: 0.,
                    }
                } else {
                    Hit {
                        end: p + d * tr.fraction,
                        normal: tr.normal.into(),
                        fraction: tr.fraction,
                    }
                }
            });
            self.jump_queued = false;
        }
    }

    fn tick(
        &mut self,
        wish: Vec3,
        shift: bool,
        wet: bool,
        arena: Option<ArenaStep>,
        cast: &impl Fn(Vec3, Vec3) -> Hit,
    ) {
        // A pad sets the takeoff velocity once. Resetting it on every tick
        // inside the trigger would keep cancelling gravity and air control.
        let pad = arena.and_then(|step| step.pad);
        let launch = pad.filter(|_| !self.on_pad);
        self.on_pad = pad.is_some();
        let grounded = !wet && self.velocity.z <= 0. && cast(self.origin, -Vec3::Z * 2.).floor();
        if let Some(velocity) = launch {
            self.velocity = velocity.into();
            self.pad_launch = true;
        } else if wet {
            self.velocity.z = if self.jump_held { 150. } else { -55. };
        } else if (grounded && self.jump_queued) || (self.swimming && self.jump_held) {
            // Carry upward motion through the surface to clear the bank.
            self.velocity.z = 270.;
        } else if grounded {
            self.velocity.z = 0.;
        }
        self.swimming = wet;
        let walking = grounded && self.velocity.z == 0. && launch.is_none();
        let motion = if arena.is_some() {
            if launch.is_none() {
                let speed = if shift { 160. } else { 320. } * if self.haste { 1.3 } else { 1. };
                self.accelerate(wish * speed, walking, wet);
            }
            self.velocity.with_z(0.) * DT
        } else {
            let speed = if shift { 320. } else { 190. };
            wish * (DT * speed * if wet { 0.65 } else { 1. })
        };
        let start = self.origin;
        let (position, mut travel) = slide(start, motion, cast);
        self.origin = position;
        // Only try the higher route when a wall blocks forward progress.
        if walking && (self.origin - start).dot(motion) < motion.length_squared() * 0.999 {
            let lifted = cast(start, Vec3::Z * (STEP + 0.125)).end;
            let (across, stepped) = slide(lifted, motion, cast);
            let down = cast(across, -Vec3::Z * (STEP + 2.));
            if down.floor() && (down.end - self.origin).dot(motion) > 0. {
                self.origin = down.end;
                travel = stepped;
            }
        }
        if arena.is_some() && travel != motion {
            // Keep tangential momentum, shedding only speed into the wall.
            self.velocity = (travel / DT).with_z(self.velocity.z);
        }
        if walking {
            // Follow downward slopes and stairs without bouncing between treads.
            let floor = cast(self.origin, -Vec3::Z * (STEP + 0.125));
            if floor.floor() {
                self.origin = floor.end;
                return;
            }
        }
        let gravity = if wet {
            0.
        } else {
            arena.map_or(GRAVITY, |step| step.gravity)
        };
        let fall = Vec3::Z * (self.velocity.z - 0.5 * gravity * DT) * DT;
        self.velocity.z -= gravity * DT;
        let hit = cast(self.origin, fall);
        self.origin = hit.end;
        if hit.fraction < 1. {
            // Gravity pulls along surfaces that are too steep to stand on.
            if fall.z < 0. && !hit.floor() && hit.normal.z > 0. {
                let tangent = fall - hit.normal * fall.dot(hit.normal);
                self.origin = cast(self.origin, tangent * (1. - hit.fraction)).end;
            } else {
                self.velocity.z = 0.;
            }
        }
    }

    fn accelerate(&mut self, target: Vec3, walking: bool, wet: bool) {
        let target = if wet { target * 0.65 } else { target };
        let mut horizontal = self.velocity.with_z(0.);
        let speed = horizontal.length();
        let desired = target.length();
        if speed > 0. && (walking || wet) {
            let stop = if desired > 0. {
                desired.min(100.)
            } else {
                100.
            };
            let drag = if wet {
                speed * 2.
            } else {
                speed.max(stop) * 6.
            };
            horizontal *= (1. - drag * DT / speed).max(0.);
        }
        if desired > 0. {
            // Limit acceleration along the requested direction only. In
            // midair, a perpendicular strafe preserves existing momentum.
            let dir = target / desired;
            let gain = (desired - horizontal.dot(dir)).max(0.);
            let rate = if walking {
                10.
            } else if wet {
                4.
            } else {
                1.
            };
            horizontal += dir * gain.min(rate * desired * DT);
        }
        self.velocity = horizontal.with_z(self.velocity.z);
    }
}

struct Hit {
    end: Vec3,
    normal: Vec3,
    fraction: f32,
}

impl Hit {
    fn floor(&self) -> bool {
        self.fraction < 1. && self.normal.z >= GROUND
    }
}

// Return the final position and the full-tick displacement projected onto
// contacted surfaces. The latter preserves speed when only part of a tick
// was spent sliding.
fn slide(mut p: Vec3, motion: Vec3, cast: &impl Fn(Vec3, Vec3) -> Hit) -> (Vec3, Vec3) {
    let mut travel = motion;
    let mut remaining = 1.;
    // Bound the work even in an acute corner where neither plane lets us pass.
    for _ in 0..4 {
        if travel.dot(motion) <= 0. {
            break;
        }
        let hit = cast(p, travel * remaining);
        p = hit.end;
        if hit.fraction >= 1. {
            break;
        }
        if hit.normal == Vec3::ZERO {
            return (p, Vec3::ZERO);
        }
        remaining *= 1. - hit.fraction;
        if hit.floor() {
            // Preserve horizontal speed on walkable ramps.
            travel.z = 0.;
            travel.z = -travel.dot(hit.normal) / hit.normal.z;
        } else {
            // A steep wall only redirects horizontal movement, never boosts us up.
            let wall = hit.normal.with_z(0.).normalize_or_zero();
            travel -= wall * travel.dot(wall);
        }
    }
    (p, travel.with_z(0.))
}

/// Some levels start in a scripted lift or a closed shaft. For a standalone
/// arena, prefer the authored start, but look for nearby open ground if stuck.
pub fn arena_start(start: Vec3, markers: &[Vec3], hulls: &Hulls) -> Vec3 {
    let candidate = |p: Vec3| -> Option<Vec3> {
        let p = [0.0, 0.5, 1.]
            .into_iter()
            .map(|rise| p + Vec3::Y * rise)
            .find(|&q| hulls.contents(true, raw(q)) != -2)?;
        let bottom = p - Vec3::Y * 128.;
        let drop = hulls.trace(true, raw(p), raw(bottom));
        if drop.start_solid || drop.fraction >= 1. || drop.normal[2] < GROUND {
            return None;
        }
        let floor = p.lerp(bottom, drop.fraction) + Vec3::Y * 0.01;
        if matches!(hulls.contents(false, raw(floor)), -5 | -4 | -2)
            || matches!(hulls.contents(false, raw(floor - Vec3::Y * 0.52)), -5 | -4)
        {
            return None;
        }
        let open = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z]
            .into_iter()
            .any(|d| hulls.trace(true, raw(floor), raw(floor + d * 1.6)).fraction >= 0.95);
        open.then_some(floor)
    };
    if let Some(p) = candidate(start) {
        return p;
    }
    markers
        .iter()
        .take(128)
        .filter_map(|&p| candidate(p))
        .min_by(|a, b| {
            a.distance_squared(start)
                .total_cmp(&b.distance_squared(start))
        })
        .unwrap_or(start)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane(p: Vec3, d: Vec3, n: Vec3, offset: f32) -> Hit {
        let start = p.dot(n) - offset;
        let end = (p + d).dot(n) - offset;
        let fraction = if end < 0. && start >= 0. {
            start / (start - end)
        } else {
            1.
        };
        Hit {
            end: p + d * fraction,
            normal: n,
            fraction,
        }
    }

    const ARENA: Option<ArenaStep> = Some(ArenaStep {
        gravity: GRAVITY,
        pad: None,
    });

    fn ground(p: Vec3, d: Vec3) -> Hit {
        plane(p, d, Vec3::Z, 0.)
    }

    #[test]
    fn legacy_maps_keep_immediate_movement_and_shift_to_sprint() {
        for (shift, speed) in [(false, 190.), (true, 320.)] {
            let mut w = Walker::new(Vec3::ZERO);
            w.tick(Vec3::X, shift, false, None, &ground);
            assert_eq!(w.origin.x, speed * DT);
            w.tick(Vec3::ZERO, shift, false, None, &ground);
            assert_eq!(w.origin.x, speed * DT);
        }
    }

    #[test]
    fn arena_accelerates_walks_and_stops_with_friction() {
        for (shift, input, speed) in [(false, 1., 320.), (true, 1., 160.), (false, 0.4, 128.)] {
            let mut w = Walker::new(Vec3::ZERO);
            let wish = Vec3::X * input;
            w.tick(wish, shift, false, ARENA, &ground);
            assert!(w.velocity.x > 0. && w.velocity.x < speed);
            for _ in 0..60 {
                w.tick(wish, shift, false, ARENA, &ground);
            }
            assert_eq!(w.velocity, Vec3::X * speed);
            w.tick(Vec3::ZERO, shift, false, ARENA, &ground);
            assert!(w.velocity.x > 0. && w.velocity.x < speed);
            for _ in 0..60 {
                w.tick(Vec3::ZERO, shift, false, ARENA, &ground);
            }
            assert_eq!(w.velocity, Vec3::ZERO);
        }
    }

    #[test]
    fn air_strafe_preserves_forward_speed_until_wall_contact() {
        let mut w = Walker::new(Vec3::ZERO);
        w.velocity.x = 320.;
        w.jump_queued = true;
        w.tick(Vec3::Y, false, false, ARENA, &ground);
        w.jump_queued = false;
        assert!(w.origin.z > 0. && w.velocity.z > 260.);
        assert_eq!(w.velocity.x, 320.);
        assert!((w.velocity.y - 320. * DT).abs() < 0.001);
        let side_speed = w.velocity.y;
        let wall = |p, d| plane(p, d, -Vec3::X, -4.);
        w.tick(Vec3::ZERO, false, false, ARENA, &wall);
        assert_eq!(w.origin.x, 4.);
        assert_eq!(w.velocity.x, 0.);
        assert_eq!(w.velocity.y, side_speed);
    }

    #[test]
    fn pad_applies_once_per_contact_and_uses_map_gravity() {
        let mut w = Walker::new(Vec3::ZERO);
        let pad = ArenaStep {
            gravity: 400.,
            pad: Some([120., 0., 400.]),
        };
        w.tick(Vec3::ZERO, false, false, Some(pad), &ground);
        assert!(w.take_pad_launch());
        assert!(!w.take_pad_launch());
        let air = ArenaStep { pad: None, ..pad };
        for i in 1..120 {
            let step = if i < 12 { pad } else { air };
            w.tick(Vec3::ZERO, false, false, Some(step), &ground);
        }
        assert!(!w.take_pad_launch());
        assert!(w.origin.distance(vec3(120., 0., 200.)) < 0.01);
        assert!(w.velocity.z.abs() < 0.01);
        w.tick(Vec3::ZERO, false, false, Some(pad), &ground);
        assert!(w.take_pad_launch());
        assert!(w.velocity.z > 390.);
    }

    #[test]
    fn axes_and_eye_height() {
        let at = [96., -128., 24.];
        assert_eq!(world(at), vec3(4., 0.75, -3.));
        assert_eq!(raw(world(at)), at);
        assert_eq!(raw(Walker::new(world(at)).eye()), [96., -128., 46.]);
    }

    #[test]
    fn slides_against_walls_and_follows_ramps() {
        let motion = vec3(4., 3., 0.);
        let (wall, travel) = slide(Vec3::ZERO, motion, &|p, d| plane(p, d, -Vec3::X, -2.));
        assert_eq!(wall, vec3(2., 3., 0.));
        assert_eq!(travel, vec3(0., 3., 0.));
        let (ramp, _) = slide(Vec3::ZERO, motion, &|p, d| {
            plane(p, d, vec3(-0.6, 0., 0.8), 0.)
        });
        assert!((ramp - vec3(4., 3., 3.)).length() < 0.001);
    }

    #[test]
    fn walks_up_and_down_one_step_but_cannot_scale_a_high_wall() {
        for height in [STEP, STEP + 1.] {
            let stairs = |p: Vec3, d: Vec3| {
                if p.x <= 8. && p.z < height && p.x + d.x > 8. {
                    plane(p, d, -Vec3::X, -8.)
                } else {
                    plane(p, d, Vec3::Z, if p.x > 8. { height } else { 0. })
                }
            };
            let mut w = Walker::new(Vec3::ZERO);
            for _ in 0..10 {
                w.tick(Vec3::X, false, false, None, &stairs);
            }
            if height == STEP {
                assert!(w.origin.x > 15.);
                assert_eq!(w.origin.z, STEP);
                for _ in 0..10 {
                    w.tick(-Vec3::X, false, false, None, &stairs);
                }
                assert_eq!(w.origin.z, 0.);
            } else {
                assert_eq!(w.origin, Vec3::X * 8.);
            }
        }
    }

    #[test]
    fn jumps_lands_and_swims() {
        let floor = |p, d| plane(p, d, Vec3::Z, 0.);
        let mut w = Walker::new(Vec3::ZERO);
        w.jump_queued = true;
        w.tick(Vec3::ZERO, false, false, None, &floor);
        w.jump_queued = false;
        let mut peak = 0f32;
        for _ in 0..120 {
            w.tick(Vec3::ZERO, false, false, None, &floor);
            peak = peak.max(w.origin.z);
        }
        assert!((45.0..46.0).contains(&peak));
        assert_eq!(w.origin.z, 0.);
        w.jump_held = true;
        w.tick(Vec3::ZERO, false, true, None, &floor);
        let height = w.origin.z;
        assert!(height > 0.);
        w.jump_held = false;
        w.tick(Vec3::ZERO, false, true, None, &floor);
        assert!(w.origin.z < height);
    }
}
