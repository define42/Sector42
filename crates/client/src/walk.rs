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

pub struct Walker {
    origin: Vec3,
    speed_z: f32,
    ticks: f64,
    jump_held: bool,
    jump_queued: bool,
    swimming: bool,
}

impl Walker {
    pub fn new(spawn: Vec3) -> Self {
        Self {
            origin: Vec3::from_array(raw(spawn)),
            speed_z: 0.,
            ticks: 0.,
            jump_held: false,
            jump_queued: false,
            swimming: false,
        }
    }

    pub fn eye(&self) -> Vec3 {
        world((self.origin + Vec3::Z * 22.).to_array())
    }

    pub fn update(&mut self, dt: f32, wish: Vec3, sprint: bool, jump: bool, hulls: &Hulls) {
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
            self.tick(wish, sprint, wet, &|p, d| {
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

    fn tick(&mut self, wish: Vec3, sprint: bool, wet: bool, cast: &impl Fn(Vec3, Vec3) -> Hit) {
        let grounded = !wet && self.speed_z <= 0. && cast(self.origin, -Vec3::Z * 2.).floor();
        if wet {
            self.speed_z = if self.jump_held { 150. } else { -55. };
        } else if (grounded && self.jump_queued) || (self.swimming && self.jump_held) {
            // Carry upward motion through the surface to clear the bank.
            self.speed_z = 270.;
        } else if grounded {
            self.speed_z = 0.;
        }
        self.swimming = wet;
        let walking = grounded && self.speed_z == 0.;
        let speed = if sprint { 320. } else { 190. };
        let motion = wish * (DT * speed * if wet { 0.65 } else { 1. });
        let start = self.origin;
        self.origin = slide(start, motion, cast);
        if walking {
            // Only try the higher route when a wall blocks forward progress.
            if (self.origin - start).dot(motion) < motion.length_squared() * 0.999 {
                let lifted = cast(start, Vec3::Z * (STEP + 0.125)).end;
                let across = slide(lifted, motion, cast);
                let down = cast(across, -Vec3::Z * (STEP + 2.));
                if down.floor() && (down.end - self.origin).dot(motion) > 0. {
                    self.origin = down.end;
                }
            }
            // Follow downward slopes and stairs without bouncing between treads.
            let floor = cast(self.origin, -Vec3::Z * (STEP + 0.125));
            if floor.floor() {
                self.origin = floor.end;
                return;
            }
        }
        let gravity = if wet { 0. } else { GRAVITY };
        let fall = Vec3::Z * (self.speed_z - 0.5 * gravity * DT) * DT;
        self.speed_z -= gravity * DT;
        let hit = cast(self.origin, fall);
        self.origin = hit.end;
        if hit.fraction < 1. {
            // Gravity pulls down steep surfaces that are too steep to stand on.
            if fall.z < 0. && !hit.floor() && hit.normal.z > 0. {
                let tangent = fall - hit.normal * fall.dot(hit.normal);
                self.origin = cast(self.origin, tangent * (1. - hit.fraction)).end;
            } else {
                self.speed_z = 0.;
            }
        }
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

fn slide(mut p: Vec3, motion: Vec3, cast: &impl Fn(Vec3, Vec3) -> Hit) -> Vec3 {
    let mut remaining = motion;
    // Bound the work even in an acute corner where neither plane lets us pass.
    for _ in 0..4 {
        if remaining.dot(motion) <= 0. {
            break;
        }
        let hit = cast(p, remaining);
        p = hit.end;
        if hit.fraction >= 1. || hit.normal == Vec3::ZERO {
            break;
        }
        remaining *= 1. - hit.fraction;
        if hit.floor() {
            // Preserve horizontal speed on walkable ramps.
            remaining.z = 0.;
            remaining.z = -remaining.dot(hit.normal) / hit.normal.z;
        } else {
            // A steep wall only redirects horizontal movement, never boosts us up.
            let wall = hit.normal.with_z(0.).normalize_or_zero();
            remaining -= wall * remaining.dot(wall);
        }
    }
    p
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
        let wall = slide(Vec3::ZERO, motion, &|p, d| plane(p, d, -Vec3::X, -2.));
        assert_eq!(wall, vec3(2., 3., 0.));
        let ramp = slide(Vec3::ZERO, motion, &|p, d| {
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
                w.tick(Vec3::X, false, false, &stairs);
            }
            if height == STEP {
                assert!(w.origin.x > 15.);
                assert_eq!(w.origin.z, STEP);
                for _ in 0..10 {
                    w.tick(-Vec3::X, false, false, &stairs);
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
        w.tick(Vec3::ZERO, false, false, &floor);
        w.jump_queued = false;
        let mut peak = 0f32;
        for _ in 0..120 {
            w.tick(Vec3::ZERO, false, false, &floor);
            peak = peak.max(w.origin.z);
        }
        assert!((45.0..46.0).contains(&peak));
        assert_eq!(w.origin.z, 0.);
        w.jump_held = true;
        w.tick(Vec3::ZERO, false, true, &floor);
        let height = w.origin.z;
        assert!(height > 0.);
        w.jump_held = false;
        w.tick(Vec3::ZERO, false, true, &floor);
        assert!(w.origin.z < height);
    }
}
