//! The ring: two robots, contact, the wedge and the referee.

use crate::math::{v2, V2};
use crate::rng::Rng;
use crate::robot::{Build, Reading, Robot, HALF_LENGTH, HALF_WIDTH};

pub const ARENA_HALF: f32 = 1.1;
pub const BORDER: f32 = 0.2;
pub const DT: f32 = 0.001;
/// Physics steps per control step: the policy runs at 50 Hz.
pub const SUBSTEPS: usize = 20;
pub const CONTROL_DT: f32 = DT * SUBSTEPS as f32;
const RANGE_EVERY: usize = 33;
const LINE_EVERY: usize = 10;
const CONTACT_FRICTION: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Running,
    Win(usize),
    Draw,
}

#[derive(Clone, Copy, Debug)]
pub struct Contact {
    pub point: V2,
    /// From robot 0 to robot 1.
    pub normal: V2,
    pub depth: f32,
}

#[derive(Clone, Debug)]
pub struct World {
    pub robots: [Robot; 2],
    pub contact: Option<Contact>,
    /// The robots touched at some point of the last control period.
    pub touched: bool,
    pub outcome: Outcome,
    pub limit: f32,
    tick: usize,
    rng: Rng,
}

/// Starting poses used in competition, plus one drawn at random.
fn start(rng: &mut Rng) -> [(V2, f32); 2] {
    const D: f32 = std::f32::consts::PI / 180.0;
    let mut poses = match rng.below(6) {
        0 => [(v2(-0.55, 0.0), 0.0), (v2(0.55, 0.0), 180.0 * D)],
        1 => [(v2(-0.6, -0.6), 45.0 * D), (v2(0.6, 0.6), 225.0 * D)],
        2 => [(v2(-0.55, 0.0), 0.0), (v2(0.0, 0.65), 270.0 * D)],
        3 => [(v2(-0.4, 0.0), 180.0 * D), (v2(0.6, 0.1), 180.0 * D)],
        4 => [(v2(-0.95, 0.3), 10.0 * D), (v2(0.95, -0.3), 190.0 * D)],
        _ => loop {
            let mut p = || {
                (
                    v2(rng.range(-0.8, 0.8), rng.range(-0.8, 0.8)),
                    rng.range(-3.1, 3.1),
                )
            };
            let (a, b) = (p(), p());
            if (a.0 - b.0).len() > 0.8 {
                break [a, b];
            }
        },
    };
    if rng.chance(0.5) {
        poses.swap(0, 1);
    }
    let turn = std::f32::consts::FRAC_PI_2 * rng.below(4) as f32;
    let dir = V2::from_angle(turn);
    poses.map(|(p, a)| {
        let jitter = v2(rng.range(-0.03, 0.03), rng.range(-0.03, 0.03));
        (p.rotate(dir) + jitter, a + turn + rng.range(-0.1, 0.1))
    })
}

impl World {
    /// `spread` 0 gives two nominal robots; 1 gives the full randomization used in training.
    pub fn new(seed: u64, spread: f32, limit: f32) -> Self {
        let mut rng = Rng::new(seed);
        let [a, b] = start(&mut rng);
        let builds = [
            Build::random(&mut rng, spread),
            Build::random(&mut rng, spread),
        ];
        let mut world = Self {
            robots: [
                Robot::new(builds[0], a.0, a.1),
                Robot::new(builds[1], b.0, b.1),
            ],
            contact: None,
            touched: false,
            outcome: Outcome::Running,
            limit,
            tick: 0,
            rng,
        };
        // two passes fill the latency buffer
        world.look();
        world.look();
        for robot in &mut world.robots {
            robot.sense_fast(&mut world.rng);
        }
        world
    }

    pub fn time(&self) -> f32 {
        self.tick as f32 * DT
    }

    pub fn reading(&self, who: usize) -> &Reading {
        &self.robots[who].reading
    }

    fn look(&mut self) {
        let [a, b] = &mut self.robots;
        a.sense_range(b, &mut self.rng);
        b.sense_range(a, &mut self.rng);
    }

    /// One control period with the given left and right motor commands per robot.
    pub fn step(&mut self, commands: [[f32; 2]; 2]) -> Outcome {
        for (robot, command) in self.robots.iter_mut().zip(commands) {
            robot.command = command.map(|c| {
                if c.is_finite() {
                    c.clamp(-1.0, 1.0)
                } else {
                    0.0
                }
            });
        }
        self.touched = false;
        for _ in 0..SUBSTEPS {
            if self.outcome != Outcome::Running {
                break;
            }
            self.substep();
        }
        self.outcome
    }

    fn substep(&mut self) {
        self.tick += 1;
        self.contact = find_contact(&self.robots[0], &self.robots[1]);
        self.touched |= self.contact.is_some();
        self.wedge();
        for robot in &mut self.robots {
            robot.drive(DT);
        }
        if let Some(contact) = self.contact {
            self.resolve(contact);
        }
        for robot in &mut self.robots {
            robot.advance(DT);
        }
        if self.tick.is_multiple_of(RANGE_EVERY) {
            self.look();
        }
        if self.tick.is_multiple_of(LINE_EVERY) {
            for robot in &mut self.robots {
                robot.sense_fast(&mut self.rng);
            }
        }
        let out = [0, 1].map(|i| {
            let p: V2 = self.robots[i].pos;
            p.x.abs().max(p.y.abs()) > ARENA_HALF
        });
        self.outcome = match out {
            [true, true] => Outcome::Draw,
            [true, false] => Outcome::Win(1),
            [false, true] => Outcome::Win(0),
            _ if self.time() >= self.limit => Outcome::Draw,
            _ => Outcome::Running,
        };
    }

    /// A ramp touching the side or the back of the other robot takes weight off its wheels.
    /// Nose to nose nobody gets under. This is a load transfer, not a 3D simulation.
    fn wedge(&mut self) {
        let mut lift = [0.0f32; 2];
        if let Some(c) = self.contact {
            let toward = [c.normal, -c.normal];
            let front = [0, 1].map(|i| self.robots[i].dir().dot(toward[i]));
            for i in 0..2 {
                if front[i] > 0.8 && front[1 - i] < 0.5 {
                    lift[1 - i] = 0.45
                        * (self.robots[i].command[0] + self.robots[i].command[1]).clamp(0.0, 1.0);
                }
            }
        }
        for i in 0..2 {
            let share = self.robots[1 - i].build.mass / self.robots[i].build.mass;
            let target = 1.0 - lift[i] + lift[1 - i] * share;
            // the ramp needs a moment to slide under
            self.robots[i].load += (target - self.robots[i].load) * 0.02;
        }
    }

    fn resolve(&mut self, c: Contact) {
        let [a, b] = &mut self.robots;
        let (ra, rb) = (c.point - a.pos, c.point - b.pos);
        let (ima, imb) = (1.0 / a.build.mass, 1.0 / b.build.mass);
        let (iia, iib) = (1.0 / a.build.inertia, 1.0 / b.build.inertia);
        let along =
            |axis: V2| ima + imb + ra.cross(axis).powi(2) * iia + rb.cross(axis).powi(2) * iib;
        let mut push = |impulse: V2| {
            a.vel -= impulse * ima;
            a.spin -= ra.cross(impulse) * iia;
            b.vel += impulse * imb;
            b.spin += rb.cross(impulse) * iib;
            b.velocity_at(rb) - a.velocity_at(ra)
        };
        let closing = push(V2::default());
        // no bounce; a small bias removes the overlap
        let bias = (c.depth - 0.0005).max(0.0) * 60.0;
        let normal = ((bias - closing.dot(c.normal)) / along(c.normal)).max(0.0);
        let sliding = push(c.normal * normal);
        let tangent = c.normal.perp();
        let limit = CONTACT_FRICTION * normal;
        let friction = (-sliding.dot(tangent) / along(tangent)).clamp(-limit, limit);
        push(tangent * friction);
    }
}

/// Separating axis test between the two bodies. The point is the middle of the overlap.
pub fn find_contact(a: &Robot, b: &Robot) -> Option<Contact> {
    let gap = b.pos - a.pos;
    let reach = 2.0 * (HALF_LENGTH * HALF_LENGTH + HALF_WIDTH * HALF_WIDTH).sqrt();
    if gap.dot(gap) > reach * reach {
        return None;
    }
    let (da, db) = (a.dir(), b.dir());
    let mut best = (f32::INFINITY, V2::default());
    for axis in [da, da.perp(), db, db.perp()] {
        let radius =
            |d: V2| HALF_LENGTH * d.dot(axis).abs() + HALF_WIDTH * d.perp().dot(axis).abs();
        let depth = radius(da) + radius(db) - gap.dot(axis).abs();
        if depth <= 0.0 {
            return None;
        }
        if depth < best.0 {
            best = (depth, if gap.dot(axis) < 0.0 { -axis } else { axis });
        }
    }
    let inside = |p: V2, r: &Robot, d: V2| {
        let q = (p - r.pos).unrotate(d);
        q.x.abs() <= HALF_LENGTH + 1e-4 && q.y.abs() <= HALF_WIDTH + 1e-4
    };
    let (mut sum, mut n) = (V2::default(), 0.0);
    for (corners, other, d) in [(a.corners(), b, db), (b.corners(), a, da)] {
        for p in corners {
            if inside(p, other, d) {
                sum += p;
                n += 1.0;
            }
        }
    }
    let point = if n > 0.0 {
        sum * (1.0 / n)
    } else {
        a.pos + gap * 0.5
    };
    Some(Contact {
        point,
        normal: best.1,
        depth: best.0,
    })
}
