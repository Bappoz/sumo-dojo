//! Plain functions for the page: numbers in, pointers out, no glue library.
#![allow(clippy::missing_safety_doc)]

use crate::policy::{Net, Player, Script, PARAMS};
use crate::robot::{LINE_COUNT, TOF_COUNT};
use crate::train::{exam, Rival, Trainer};
use crate::world::{Outcome, World};
use std::cell::RefCell;

struct Show {
    world: World,
    players: [Player; 2],
}

#[derive(Default)]
struct State {
    /// Shared scratch: the page writes inputs and reads results here.
    io: Vec<f32>,
    text: String,
    trainer: Option<Trainer>,
    show: Option<Show>,
    /// The whole generation fighting at once.
    grid: Vec<Show>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::default();
}

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

#[no_mangle]
pub extern "C" fn params() -> usize {
    PARAMS
}

/// Resizes the scratch buffer and returns where it lives.
#[no_mangle]
pub extern "C" fn io(len: usize) -> *mut f32 {
    with(|s| {
        s.io.clear();
        s.io.resize(len, 0.0);
        s.io.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn io_len() -> usize {
    with(|s| s.io.len())
}

#[no_mangle]
pub extern "C" fn train_new(seed: u32, pairs: usize, matches: usize) {
    with(|s| {
        let mut trainer = Trainer::new(u64::from(seed));
        trainer.config.pairs = pairs.clamp(4, 256);
        trainer.config.matches = matches.clamp(1, 32);
        s.trainer = Some(trainer);
    });
}

/// Continues from the weights in the scratch buffer.
#[no_mangle]
pub extern "C" fn train_resume(seed: u32, pairs: usize, matches: usize, generation: usize) -> bool {
    with(|s| {
        if s.io.len() != PARAMS || !s.io.iter().all(|w| w.is_finite()) {
            return false;
        }
        let mut trainer = Trainer::resume(u64::from(seed), s.io.clone(), generation);
        trainer.config.pairs = pairs.clamp(4, 256);
        trainer.config.matches = matches.clamp(1, 32);
        s.trainer = Some(trainer);
        true
    })
}

#[no_mangle]
pub extern "C" fn train_reward(hunt: f32, push: f32, caution: f32, haste: f32) {
    with(|s| {
        if let Some(t) = &mut s.trainer {
            t.reward.hunt = hunt;
            t.reward.push = push;
            t.reward.caution = caution;
            t.reward.haste = haste;
        }
    });
}

/// Leaves the packed trainer in the scratch buffer.
#[no_mangle]
pub extern "C" fn train_pack() -> *const f32 {
    with(|s| {
        s.io = s.trainer.as_ref().map(Trainer::pack).unwrap_or_default();
        s.io.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn train_unpack() -> bool {
    with(|s| {
        s.trainer = Trainer::unpack(&s.io);
        s.trainer.is_some()
    })
}

#[no_mangle]
pub extern "C" fn train_score(index: usize) -> f32 {
    with(|s| s.trainer.as_ref().map_or(f32::NAN, |t| t.score(index)))
}

/// Scores of every candidate are in the scratch buffer. Returns the new generation.
#[no_mangle]
pub extern "C" fn train_update() -> usize {
    with(|s| match &mut s.trainer {
        Some(t) if s.io.len() == t.candidates() => {
            t.update(&s.io);
            t.generation
        }
        _ => 0,
    })
}

#[no_mangle]
pub extern "C" fn train_center() -> *const f32 {
    with(|s| {
        s.io = s
            .trainer
            .as_ref()
            .map(|t| t.center.clone())
            .unwrap_or_default();
        s.io.as_ptr()
    })
}

/// Weights in the scratch buffer; packs wins, draws and losses in one number.
#[no_mangle]
pub extern "C" fn exam_script(kind: usize, matches: usize, offset: u32) -> u32 {
    with(|s| {
        if s.io.len() != PARAMS {
            return 0;
        }
        let [w, d, l] = exam(
            &s.io,
            &Rival::Script(kind),
            matches.min(255),
            u64::from(offset),
        );
        (w << 16 | d << 8 | l) as u32
    })
}

#[no_mangle]
pub extern "C" fn show_new(seed: u32, spread: f32, limit: f32) {
    with(|s| {
        let idle = || Player::Script(Script::Idle);
        s.show = Some(Show {
            world: World::new(u64::from(seed), spread, limit),
            players: [idle(), idle()],
        });
    });
}

/// kind 0..=2 are the scripts, 3 is the network in the scratch buffer, 4 is manual.
#[no_mangle]
pub extern "C" fn show_player(who: usize, kind: usize, seed: u32) -> bool {
    with(|s| {
        let Some(show) = &mut s.show else {
            return false;
        };
        if who > 1 {
            return false;
        }
        show.players[who] = match kind {
            0..=2 => Player::Script(Script::new(kind, u64::from(seed))),
            3 if s.io.len() == PARAMS && s.io.iter().all(|w| w.is_finite()) => {
                Player::Net(Net::new(s.io.clone()))
            }
            4 => Player::Manual([0.0; 2]),
            _ => return false,
        };
        true
    })
}

#[no_mangle]
pub extern "C" fn show_drive(who: usize, left: f32, right: f32) {
    with(|s| {
        if let Some(Player::Manual(c)) = s.show.as_mut().and_then(|v| v.players.get_mut(who)) {
            *c = [left, right];
        }
    });
}

/// One control step (20 ms). Returns 0 running, 1 or 2 for the winner, 3 for a draw.
#[no_mangle]
pub extern "C" fn show_step() -> u32 {
    with(|s| {
        let Some(show) = &mut s.show else { return 3 };
        let commands = [0, 1].map(|i| show.players[i].act(show.world.reading(i)));
        match show.world.step(commands) {
            Outcome::Running => 0,
            Outcome::Win(i) => i as u32 + 1,
            Outcome::Draw => 3,
        }
    })
}

pub const VIEW: usize = 3 + 2 * (3 + 2 + 2 + 1 + TOF_COUNT + LINE_COUNT);

/// time, contact x, contact y (NaN if apart), then for each robot:
/// x, y, yaw, wheel speeds, commands, load, distances, line sensors.
#[no_mangle]
pub extern "C" fn show_view() -> *const f32 {
    with(|s| {
        s.io.clear();
        if let Some(show) = &s.show {
            let w = &show.world;
            let c = w.contact.map_or([f32::NAN; 2], |c| [c.point.x, c.point.y]);
            s.io.extend([w.time(), c[0], c[1]]);
            for r in &w.robots {
                s.io.extend([r.pos.x, r.pos.y, r.yaw]);
                s.io.extend(r.wheels);
                s.io.extend(r.command);
                s.io.push(r.load);
                s.io.extend(r.reading.tof);
                s.io.extend(r.reading.line);
            }
            debug_assert_eq!(s.io.len(), VIEW);
        }
        s.io.as_ptr()
    })
}

/// Puts every candidate of the current generation in its own ring, exactly as in training match `k`.
#[no_mangle]
pub extern "C" fn grid_new(k: usize) -> usize {
    with(|s| {
        s.grid = s.trainer.as_ref().map_or_else(Vec::new, |t| {
            (0..t.candidates())
                .map(|i| {
                    let (world, players) = t.fight(i, k);
                    Show { world, players }
                })
                .collect()
        });
        s.grid.len()
    })
}

/// Advances every ring one control step. Per ring: x, y, yaw of both robots and the outcome.
#[no_mangle]
pub extern "C" fn grid_step() -> *const f32 {
    with(|s| {
        s.io.clear();
        for show in &mut s.grid {
            if show.world.outcome == Outcome::Running {
                let commands = [0, 1].map(|i| show.players[i].act(show.world.reading(i)));
                show.world.step(commands);
            }
            for r in &show.world.robots {
                s.io.extend([r.pos.x, r.pos.y, r.yaw]);
            }
            s.io.push(match show.world.outcome {
                Outcome::Running => 0.0,
                Outcome::Win(i) => i as f32 + 1.0,
                Outcome::Draw => 3.0,
            });
        }
        s.io.as_ptr()
    })
}

/// Weights in the scratch buffer; returns the C header as UTF-8.
#[no_mangle]
pub extern "C" fn export_header() -> *const u8 {
    with(|s| {
        s.text = if s.io.len() == PARAMS {
            crate::export::header(&s.io)
        } else {
            String::new()
        };
        s.text.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn text_len() -> usize {
    with(|s| s.text.len())
}
