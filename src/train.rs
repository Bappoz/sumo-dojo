//! Evolution strategies with self-play. A candidate is fully described by (seed, index),
//! so any worker can rebuild it and only scores travel back.

use crate::math::V2;
use crate::policy::{Net, Player, Script, PARAMS, SCRIPTS};
use crate::rng::Rng;
use crate::world::{Outcome, World, ARENA_HALF, CONTROL_DT};

/// What the robot is paid for. The visitor changes this and gets another personality.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reward {
    pub win: f32,
    /// Facing and closing in on the opponent.
    pub hunt: f32,
    /// Moving the opponent toward the edge.
    pub push: f32,
    /// Staying away from the border.
    pub caution: f32,
    /// Finishing early.
    pub haste: f32,
}

impl Default for Reward {
    fn default() -> Self {
        Self {
            win: 1.0,
            hunt: 0.5,
            push: 0.5,
            caution: 0.2,
            haste: 0.3,
        }
    }
}

pub const MATCH_LIMIT: f32 = 12.0;

/// Plays one match. Returns the outcome for player 0 and its reward.
pub fn play(players: &mut [Player; 2], seed: u64, spread: f32, reward: &Reward) -> (Outcome, f32) {
    let mut world = World::new(seed, spread, MATCH_LIMIT);
    let edge = |p: V2| p.x.abs().max(p.y.abs()) / ARENA_HALF;
    let (mut hunt, mut danger, mut steps) = (0.0, 0.0, 0.0);
    let mut pushed = 0.0;
    while world.outcome == Outcome::Running {
        let before = edge(world.robots[1].pos);
        let commands = [0, 1].map(|i| players[i].act(world.reading(i)));
        world.step(commands);
        let [me, other] = &world.robots;
        let gap = other.pos - me.pos;
        let distance = gap.len().max(1e-3);
        hunt += me.dir().dot(gap) / distance * (1.0 - distance / 3.2);
        danger += (edge(me.pos) - 0.75).max(0.0) * 4.0;
        if world.touched {
            pushed += edge(other.pos) - before;
        }
        steps += 1.0;
    }
    let result = match world.outcome {
        Outcome::Win(0) => 1.0,
        Outcome::Win(_) => -1.0,
        _ => -0.7,
    };
    let left = 1.0 - steps * CONTROL_DT / MATCH_LIMIT;
    let score =
        reward.win * result + reward.hunt * hunt / steps + reward.push * pushed.clamp(-1.0, 1.0)
            - reward.caution * danger / steps
            + reward.haste * left * result.max(0.0);
    (world.outcome, score)
}

#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Mirrored pairs per generation.
    pub pairs: usize,
    pub matches: usize,
    pub sigma: f32,
    pub rate: f32,
    pub decay: f32,
    /// Generations between two entries in the league.
    pub league_every: usize,
    pub league_size: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            pairs: 48,
            matches: 6,
            sigma: 0.08,
            rate: 0.03,
            decay: 0.002,
            league_every: 10,
            league_size: 12,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Trainer {
    pub config: Config,
    pub reward: Reward,
    pub center: Vec<f32>,
    pub league: Vec<Vec<f32>>,
    pub generation: usize,
    pub seed: u64,
    /// Steps the optimizer has taken. Not the generation: a resumed robot starts with a new optimizer.
    updates: i32,
    m: Vec<f32>,
    v: Vec<f32>,
}

impl Trainer {
    pub fn new(seed: u64) -> Self {
        let mut rng = Rng::stream(seed, u64::MAX);
        let center = (0..PARAMS).map(|_| 0.15 * rng.normal()).collect();
        Self {
            config: Config::default(),
            reward: Reward::default(),
            center,
            league: Vec::new(),
            generation: 0,
            seed,
            updates: 0,
            m: vec![0.0; PARAMS],
            v: vec![0.0; PARAMS],
        }
    }

    /// Picks up a saved robot. The optimizer and the league start fresh.
    pub fn resume(seed: u64, center: Vec<f32>, generation: usize) -> Self {
        assert_eq!(center.len(), PARAMS);
        Self {
            league: vec![center.clone()],
            center,
            generation,
            ..Self::new(seed)
        }
    }

    /// Everything a worker needs to score candidates, as plain numbers.
    pub fn pack(&self) -> Vec<f32> {
        let c = &self.config;
        let r = &self.reward;
        let mut out = vec![
            f32::from_bits(self.seed as u32),
            f32::from_bits((self.seed >> 32) as u32),
            self.generation as f32,
            c.pairs as f32,
            c.matches as f32,
            c.sigma,
            r.win,
            r.hunt,
            r.push,
            r.caution,
            r.haste,
            self.league.len() as f32,
        ];
        out.extend(&self.center);
        out.extend(self.league.iter().flatten());
        out
    }

    /// Rebuilds a scoring copy. The optimizer state stays with whoever calls `update`.
    pub fn unpack(data: &[f32]) -> Option<Self> {
        const HEAD: usize = 12;
        let league = *data.get(HEAD - 1)? as usize;
        if data.len() != HEAD + PARAMS * (1 + league) {
            return None;
        }
        let mut nets = data[HEAD..].chunks_exact(PARAMS).map(<[f32]>::to_vec);
        Some(Self {
            config: Config {
                pairs: data[3] as usize,
                matches: data[4] as usize,
                sigma: data[5],
                ..Config::default()
            },
            reward: Reward {
                win: data[6],
                hunt: data[7],
                push: data[8],
                caution: data[9],
                haste: data[10],
            },
            center: nets.next()?,
            league: nets.collect(),
            generation: data[2] as usize,
            seed: u64::from(data[0].to_bits()) | u64::from(data[1].to_bits()) << 32,
            updates: 0,
            m: vec![0.0; PARAMS],
            v: vec![0.0; PARAMS],
        })
    }

    pub fn candidates(&self) -> usize {
        2 * self.config.pairs
    }

    fn generation_seed(&self) -> u64 {
        self.seed
            .wrapping_mul(0x5851_f42d_4c95_7f2d)
            .wrapping_add(self.generation as u64)
    }

    /// Candidates come in mirrored pairs: 2k adds the noise, 2k+1 subtracts it.
    pub fn candidate(&self, index: usize) -> Vec<f32> {
        let mut rng = Rng::stream(self.generation_seed(), (index / 2) as u64);
        let step = if index.is_multiple_of(2) {
            self.config.sigma
        } else {
            -self.config.sigma
        };
        self.center
            .iter()
            .map(|c| c + step * rng.normal())
            .collect()
    }

    /// Same opponents and same starts for everyone in the generation: only the brain differs.
    pub fn score(&self, index: usize) -> f32 {
        let weights = self.candidate(index);
        let total: f32 = (0..self.config.matches)
            .map(|k| {
                let seed = self.match_seed(k);
                let mut players = [
                    Player::Net(Net::new(weights.clone())),
                    self.opponent(k, seed),
                ];
                play(&mut players, seed, 1.0, &self.reward).1
            })
            .sum();
        total / self.config.matches as f32
    }

    fn match_seed(&self, k: usize) -> u64 {
        Rng::stream(self.generation_seed() ^ 0xd6e8_feb8_6659_fd93, k as u64).next_u64()
    }

    /// Training match `k` of a candidate, ready to be watched.
    pub fn fight(&self, index: usize, k: usize) -> (World, [Player; 2]) {
        let seed = self.match_seed(k);
        let players = [
            Player::Net(Net::new(self.candidate(index))),
            self.opponent(k, seed),
        ];
        (World::new(seed, 1.0, MATCH_LIMIT), players)
    }

    /// Half of the matches against scripts, half against past versions of itself.
    fn opponent(&self, k: usize, seed: u64) -> Player {
        let mut rng = Rng::stream(seed, 1);
        if k % 2 == 1 && !self.league.is_empty() {
            return Player::Net(Net::new(self.league[rng.below(self.league.len())].clone()));
        }
        // easy rivals never disappear, or the robot forgets how to beat a box that stands still
        let kind = match rng.unit() {
            u if u < 0.2 => 0,
            u if u < 0.45 => 1,
            _ => SCRIPTS - 1,
        };
        Player::Script(Script::new(kind, seed))
    }

    /// Moves the center with the scores of every candidate, in order.
    pub fn update(&mut self, scores: &[f32]) {
        assert_eq!(scores.len(), self.candidates());
        assert!(
            self.config.pairs > 0 && self.config.sigma > 0.0,
            "a generation without variation teaches nothing"
        );
        let mut order: Vec<usize> = (0..scores.len()).collect();
        order.sort_by(|a, b| scores[*a].total_cmp(&scores[*b]));
        // centered ranks: one lucky match cannot dominate the step
        let mut rank = vec![0.0; scores.len()];
        for (place, index) in order.into_iter().enumerate() {
            rank[index] = place as f32 / (scores.len() - 1) as f32 - 0.5;
        }
        let mut grad = vec![0.0f32; PARAMS];
        for pair in 0..self.config.pairs {
            let weight = rank[2 * pair] - rank[2 * pair + 1];
            let mut rng = Rng::stream(self.generation_seed(), pair as u64);
            for g in &mut grad {
                *g += weight * rng.normal();
            }
        }
        self.generation += 1;
        let scale = 1.0 / (self.config.pairs as f32 * self.config.sigma);
        self.updates += 1;
        let t = self.updates;
        let (b1, b2) = (0.9f32, 0.999f32);
        // smaller steps as the robot matures
        let cool = 1.0 / (1.0 + self.generation as f32 / 1000.0);
        let rate = self.config.rate * cool * (1.0 - b2.powi(t)).sqrt() / (1.0 - b1.powi(t));
        for i in 0..PARAMS {
            let g = grad[i] * scale - self.config.decay * self.center[i];
            self.m[i] = b1 * self.m[i] + (1.0 - b1) * g;
            self.v[i] = b2 * self.v[i] + (1.0 - b2) * g * g;
            self.center[i] += rate * self.m[i] / (self.v[i].sqrt() + 1e-8);
        }
        if self.generation.is_multiple_of(self.config.league_every) {
            if self.league.len() == self.config.league_size {
                // keep the oldest half sparse and the newest half fresh
                self.league.remove(
                    self.generation / self.config.league_every % (self.config.league_size / 2),
                );
            }
            self.league.push(self.center.clone());
        }
    }
}

/// Wins, draws and losses against one opponent, on seeds never used in training.
pub fn exam(weights: &[f32], rival: &Rival, matches: usize, offset: u64) -> [usize; 3] {
    let mut table = [0; 3];
    for k in 0..matches {
        let seed = Rng::stream(0x7e57_7e57, offset + k as u64).next_u64();
        let other = match rival {
            Rival::Script(kind) => Player::Script(Script::new(*kind, seed)),
            Rival::Net(w) => Player::Net(Net::new(w.clone())),
        };
        let mut players = [Player::Net(Net::new(weights.to_vec())), other];
        let slot = match play(&mut players, seed, 1.0, &Reward::default()).0 {
            Outcome::Win(0) => 0,
            Outcome::Win(_) => 2,
            _ => 1,
        };
        table[slot] += 1;
    }
    table
}

pub enum Rival {
    Script(usize),
    Net(Vec<f32>),
}
