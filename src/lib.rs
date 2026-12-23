//! A sumo robot that learns by itself: physics, sensors, a tiny recurrent network,
//! evolution with self-play and a C exporter for the microcontroller.

pub mod export;
pub mod math;
pub mod policy;
pub mod rng;
pub mod robot;
pub mod train;
pub mod world;

#[cfg(target_arch = "wasm32")]
mod web;
