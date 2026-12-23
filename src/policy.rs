//! The brain: a small recurrent network that fits in 2 KB, and hand-written opponents.

use crate::robot::{Reading, LINE_COUNT, TOF_COUNT, TOF_RANGE};

pub const INPUTS: usize = TOF_COUNT + LINE_COUNT + 1 + 2 + 2;
pub const HIDDEN: usize = 16;
pub const OUTPUTS: usize = 2;
const ROW: usize = INPUTS + HIDDEN + 1;
pub const PARAMS: usize = HIDDEN * ROW + OUTPUTS * (HIDDEN + 1);

/// Network inputs, all close to [-1, 1]. The exported C code uses the same order.
pub fn encode(r: &Reading, last: [f32; 2]) -> [f32; INPUTS] {
    let mut x = [0.0; INPUTS];
    for (slot, d) in x.iter_mut().zip(r.tof) {
        *slot = 1.0 - d / TOF_RANGE;
    }
    x[TOF_COUNT..TOF_COUNT + LINE_COUNT].copy_from_slice(&r.line);
    let rest = &mut x[TOF_COUNT + LINE_COUNT..];
    rest[0] = (r.yaw_rate / 10.0).clamp(-1.0, 1.0);
    rest[1..3].copy_from_slice(&r.current);
    rest[3..5].copy_from_slice(&last);
    x
}

#[derive(Clone, Debug)]
pub struct Net {
    pub weights: Vec<f32>,
    pub hidden: [f32; HIDDEN],
    pub last: [f32; 2],
}

impl Net {
    pub fn new(weights: Vec<f32>) -> Self {
        assert_eq!(weights.len(), PARAMS);
        Self {
            weights,
            hidden: [0.0; HIDDEN],
            last: [0.0; 2],
        }
    }

    pub fn act(&mut self, reading: &Reading) -> [f32; 2] {
        let x = encode(reading, self.last);
        self.forward(&x)
    }

    pub fn forward(&mut self, x: &[f32; INPUTS]) -> [f32; 2] {
        let mut next = [0.0; HIDDEN];
        for (slot, row) in next.iter_mut().zip(self.weights.chunks_exact(ROW)) {
            let mut sum = row[ROW - 1];
            for (w, v) in row.iter().zip(x.iter().chain(&self.hidden)) {
                sum += w * v;
            }
            *slot = sum.tanh();
        }
        self.hidden = next;
        let tail = &self.weights[HIDDEN * ROW..];
        for (slot, row) in self.last.iter_mut().zip(tail.chunks_exact(HIDDEN + 1)) {
            let mut sum = row[HIDDEN];
            for (w, v) in row.iter().zip(&self.hidden) {
                sum += w * v;
            }
            *slot = sum.tanh();
        }
        self.last
    }
}

/// Opponents written by hand, from harmless to serious.
#[derive(Clone, Debug)]
pub enum Script {
    /// A box that does nothing.
    Idle,
    /// Drives around at random and backs off the border.
    Wander { turn: f32, left: u32, seed: u32 },
    /// Search, track, attack and escape from the border.
    Hunter { side: f32, escape: u32, lost: u32 },
}

pub const SCRIPTS: usize = 3;

impl Script {
    pub fn new(kind: usize, seed: u64) -> Self {
        match kind {
            0 => Self::Idle,
            1 => Self::Wander {
                turn: 0.0,
                left: 0,
                seed: seed as u32 | 1,
            },
            _ => Self::Hunter {
                side: if seed & 1 == 0 { 1.0 } else { -1.0 },
                escape: 0,
                lost: 0,
            },
        }
    }

    pub fn act(&mut self, r: &Reading) -> [f32; 2] {
        let front = r.line[0] > 0.5 || r.line[1] > 0.5;
        match self {
            Self::Idle => [0.0, 0.0],
            Self::Wander { turn, left, seed } => {
                if front {
                    *left = 25;
                    *turn = 2.0;
                } else if *left == 0 {
                    // xorshift: enough for a wandering box
                    *seed ^= *seed << 13;
                    *seed ^= *seed >> 17;
                    *seed ^= *seed << 5;
                    *left = 15 + *seed % 50;
                    *turn = (*seed >> 8 & 0xff) as f32 / 128.0 - 1.0;
                }
                *left -= 1;
                if *turn > 1.5 {
                    return if *left > 12 {
                        [-0.6, -0.6]
                    } else {
                        [-0.5, 0.5]
                    };
                }
                [0.4 - 0.25 * *turn, 0.4 + 0.25 * *turn]
            }
            Self::Hunter { side, escape, lost } => {
                let near = r.tof.iter().copied().fold(TOF_RANGE, f32::min);
                // keep pushing over the line while the other one is right in front
                if front && near > 0.12 {
                    *escape = 34;
                    *side = if r.line[0] > r.line[1] { -1.0 } else { 1.0 };
                }
                if *escape > 0 {
                    *escape -= 1;
                    return if *escape > 20 {
                        [-0.85, -0.85]
                    } else {
                        [-0.6 * *side, 0.6 * *side]
                    };
                }
                if near >= TOF_RANGE {
                    *lost += 1;
                    let creep = if *lost > 60 { 0.25 } else { 0.0 };
                    return [creep - 0.45 * *side, creep + 0.45 * *side];
                }
                *lost = 0;
                const BEARING: [f32; TOF_COUNT] = [1.05, 0.44, 0.0, -0.44, -1.05];
                let (mut sum, mut total) = (0.0, 0.0);
                for (d, b) in r.tof.iter().zip(BEARING) {
                    let w = (1.0 - d / TOF_RANGE).max(0.0);
                    sum += w * b;
                    total += w;
                }
                let bearing = sum / total.max(1e-3);
                *side = if bearing >= 0.0 { 1.0 } else { -1.0 };
                let gas = if near < 0.45 { 1.0 } else { 0.72 };
                let steer = 0.9 * bearing;
                [gas - steer, gas + steer].map(|c: f32| c.clamp(-1.0, 1.0))
            }
        }
    }
}

#[derive(Clone, Debug)]
pub enum Player {
    Net(Net),
    Script(Script),
    /// Commands come from outside: a person at the keyboard.
    Manual([f32; 2]),
}

impl Player {
    pub fn act(&mut self, reading: &Reading) -> [f32; 2] {
        match self {
            Self::Net(net) => net.act(reading),
            Self::Script(script) => script.act(reading),
            Self::Manual(command) => *command,
        }
    }
}
