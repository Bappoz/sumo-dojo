//! One robot: four driven wheels in skid steer, two motor channels and the real sensor set.
//! Numbers follow the 3 kg class robot the project is based on.

use crate::math::{v2, V2};
use crate::rng::Rng;
use crate::world::{ARENA_HALF, BORDER};

pub const HALF_LENGTH: f32 = 0.10;
pub const HALF_WIDTH: f32 = 0.078;
pub const WHEEL_RADIUS: f32 = 0.0275;
const WHEEL_X: f32 = 0.0425;
const WHEEL_Y: f32 = 0.0845;
/// Slip speed where the tyre reaches full grip.
const SLIP: f32 = 0.05;
const WHEEL_INERTIA: f32 = 1.2e-4;
const G: f32 = 9.81;

pub const TOF_COUNT: usize = 5;
pub const TOF_RANGE: f32 = 1.6;
/// Position on the chassis and heading of each distance sensor, left to right.
pub const TOF: [(V2, f32); TOF_COUNT] = [
    (v2(0.060, 0.060), std::f32::consts::FRAC_PI_3),
    (v2(0.076, 0.040), 0.4363),
    (v2(0.081, 0.000), 0.0),
    (v2(0.076, -0.040), -0.4363),
    (v2(0.060, -0.060), -std::f32::consts::FRAC_PI_3),
];
const TOF_FAN: [f32; 3] = [-0.19, 0.0, 0.19];
pub const LINE_COUNT: usize = 3;
pub const LINE: [V2; LINE_COUNT] = [v2(0.050, 0.050), v2(0.050, -0.050), v2(-0.058, 0.0)];

/// Physical constants of one unit. Randomized in training so the policy survives a real robot.
#[derive(Clone, Copy, Debug)]
pub struct Build {
    pub mass: f32,
    pub inertia: f32,
    pub grip: f32,
    pub stall_torque: f32,
    pub no_load: f32,
    /// Battery voltage over nominal.
    pub charge: f32,
    pub noise: f32,
}

impl Default for Build {
    fn default() -> Self {
        Self {
            mass: 2.8,
            inertia: 0.0145,
            grip: 1.1,
            stall_torque: 0.55,
            no_load: 52.4,
            charge: 1.0,
            noise: 1.0,
        }
    }
}

impl Build {
    pub fn random(rng: &mut Rng, spread: f32) -> Self {
        let base = Self::default();
        let mut around = |v: f32, by: f32| v * (1.0 + spread * by * rng.range(-1.0, 1.0));
        Self {
            mass: around(base.mass, 0.10),
            inertia: around(base.inertia, 0.20),
            grip: around(base.grip, 0.30),
            stall_torque: around(base.stall_torque, 0.15),
            no_load: around(base.no_load, 0.10),
            charge: around(base.charge, 0.10),
            noise: around(base.noise, 0.8),
        }
    }
}

/// What the electronics board delivers. Nothing here is ground truth.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    /// Distance in metres; `TOF_RANGE` when nothing is seen.
    pub tof: [f32; TOF_COUNT],
    /// 0 on black, 1 on the white border.
    pub line: [f32; LINE_COUNT],
    pub yaw_rate: f32,
    /// Motor current of the left and right channel, over stall current.
    pub current: [f32; 2],
}

#[derive(Clone, Debug)]
pub struct Robot {
    pub build: Build,
    pub pos: V2,
    pub yaw: f32,
    pub vel: V2,
    pub spin: f32,
    /// Wheel speed of the left and right side, rad/s.
    pub wheels: [f32; 2],
    pub command: [f32; 2],
    pub reading: Reading,
    /// Fresh sample waiting for the sensor latency.
    pending: [f32; TOF_COUNT],
    /// Share of the weight carried by the wheels; changes when a wedge gets under someone.
    pub load: f32,
    current: [f32; 2],
}

impl Robot {
    pub fn new(build: Build, pos: V2, yaw: f32) -> Self {
        let reading = Reading {
            tof: [TOF_RANGE; TOF_COUNT],
            ..Reading::default()
        };
        Self {
            build,
            pos,
            yaw,
            vel: V2::default(),
            spin: 0.0,
            wheels: [0.0; 2],
            command: [0.0; 2],
            reading,
            pending: [TOF_RANGE; TOF_COUNT],
            load: 1.0,
            current: [0.0; 2],
        }
    }

    pub fn dir(&self) -> V2 {
        V2::from_angle(self.yaw)
    }

    pub fn velocity_at(&self, arm: V2) -> V2 {
        self.vel + arm.perp() * self.spin
    }

    /// Motors and tyres for one step.
    pub fn drive(&mut self, dt: f32) {
        let dir = self.dir();
        let side = dir.perp();
        let b = self.build;
        let grip = b.grip * b.mass * G * self.load.max(0.0) / 4.0;
        let (mut force, mut torque) = (V2::default(), 0.0);
        for (channel, y) in [(0, WHEEL_Y), (1, -WHEEL_Y)] {
            let u = self.command[channel].clamp(-1.0, 1.0) * b.charge;
            // two motors per side, straight torque-speed line
            let stall = 2.0 * b.stall_torque;
            let damping = stall / b.no_load;
            let patches = [WHEEL_X, -WHEEL_X].map(|x| {
                let arm = v2(x, y).rotate(dir);
                let v = self.velocity_at(arm);
                let along = v.dot(dir);
                let across = v.dot(side);
                let slip = v2(self.wheels[channel] * WHEEL_RADIUS - along, -across);
                (arm, along, across, grip / slip.len().max(SLIP))
            });
            // implicit in wheel speed: the wheel is light and the tyre is stiff
            let (mut top, mut bottom) = (stall * u, damping);
            for (_, along, _, c) in patches {
                top += WHEEL_RADIUS * c * along;
                bottom += WHEEL_RADIUS * WHEEL_RADIUS * c;
            }
            let inertia = 2.0 * WHEEL_INERTIA / dt;
            let speed = (inertia * self.wheels[channel] + top) / (inertia + bottom);
            self.wheels[channel] = speed;
            self.current[channel] = ((stall * u - damping * speed) / stall).abs();
            for (arm, along, across, c) in patches {
                let slip = v2(speed * WHEEL_RADIUS - along, -across);
                // the friction circle still rules after the implicit solve
                let k = c.min(grip / slip.len().max(1e-6));
                let f = dir * (slip.x * k) + side * (slip.y * k);
                force += f;
                torque += arm.cross(f);
            }
        }
        self.vel += force * (dt / b.mass);
        self.spin += torque * dt / b.inertia;
    }

    pub fn advance(&mut self, dt: f32) {
        self.pos += self.vel * dt;
        self.yaw = crate::math::wrap(self.yaw + self.spin * dt);
    }

    /// Line, gyro and current sensors: fast and nearly free of latency.
    pub fn sense_fast(&mut self, rng: &mut Rng) {
        let dir = self.dir();
        let noise = self.build.noise;
        for (value, mount) in self.reading.line.iter_mut().zip(LINE) {
            let p = self.pos + mount.rotate(dir);
            let reach = p.x.abs().max(p.y.abs());
            let white = reach > ARENA_HALF - BORDER && reach < ARENA_HALF;
            *value = (f32::from(white) + 0.03 * noise * rng.normal()).clamp(0.0, 1.0);
        }
        self.reading.yaw_rate = self.spin + 0.02 * noise * rng.normal();
        for (value, real) in self.reading.current.iter_mut().zip(self.current) {
            *value = (real + 0.02 * noise * rng.normal()).max(0.0);
        }
    }

    /// Distance sensors: a new sample appears only when the previous one is delivered.
    pub fn sense_range(&mut self, other: &Robot, rng: &mut Rng) {
        self.reading.tof = self.pending;
        let dir = self.dir();
        let noise = self.build.noise;
        for (value, (mount, angle)) in self.pending.iter_mut().zip(TOF) {
            let from = self.pos + mount.rotate(dir);
            let real = TOF_FAN
                .iter()
                .map(|fan| other.hit(from, V2::from_angle(self.yaw + angle + fan)))
                .fold(TOF_RANGE, f32::min);
            *value = if real >= TOF_RANGE || rng.chance(0.004 * noise) {
                TOF_RANGE
            } else {
                (real + noise * rng.normal() * (0.003 + 0.03 * real)).clamp(0.0, TOF_RANGE)
            };
        }
    }

    /// Distance along a ray to this robot's body.
    pub fn hit(&self, from: V2, ray: V2) -> f32 {
        let dir = self.dir();
        let p = (from - self.pos).unrotate(dir);
        let d = ray.unrotate(dir);
        let (mut near, mut far) = (0.0f32, f32::INFINITY);
        for (p, d, half) in [(p.x, d.x, HALF_LENGTH), (p.y, d.y, HALF_WIDTH)] {
            if d.abs() < 1e-6 {
                if p.abs() > half {
                    return f32::INFINITY;
                }
                continue;
            }
            let (a, b) = ((-half - p) / d, (half - p) / d);
            near = near.max(a.min(b));
            far = far.min(a.max(b));
        }
        if near <= far {
            near
        } else {
            f32::INFINITY
        }
    }

    pub fn corners(&self) -> [V2; 4] {
        let dir = self.dir();
        [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
            .map(|(x, y)| self.pos + v2(x * HALF_LENGTH, y * HALF_WIDTH).rotate(dir))
    }
}
