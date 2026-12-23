# sumo-dojo

A sumo robot that nobody programmed. It learns to fight inside your browser, and its brain leaves as one C file for an ESP32.

**[Open the dojo](https://bappoz.github.io/sumo-dojo/)** (Portuguese and English, works on a phone)

![The green robot, trained here, finds the red one with its distance sensors](docs/match.webp)

## What you can do on the page

- Watch the champion fight and drag the slider back to see the same robot when it knew nothing.
- Train your own from zero. Each generation, 96 variations fight at the same time in Web Workers, and you can watch all 96 rings live.
- Change what earns points (chasing, pushing, avoiding the edge, finishing early) and see a different personality come out.
- Drive the red robot yourself, with a finger, the mouse or the arrow keys.
- Download `brain.h` and run it on a microcontroller.

There is no server. The simulator is Rust compiled to WebAssembly, about 110 KB, with zero dependencies.

## How it works

**The body** (`src/robot.rs`, `src/world.rs`). A four-wheel skid-steer robot seen from above, stepped at 1 kHz: DC motors with a torque curve, tyres with a friction circle, body-to-body contact with impulses, and a ramp that takes weight off the opponent's wheels. It senses what a real one can sense: five time-of-flight distances at 30 Hz with noise, range limits and one frame of delay, three line sensors, turn rate and motor current.

**The brain** (`src/policy.rs`). A recurrent network with 13 inputs, 16 hidden units and 2 outputs. 514 numbers, 2 KB. Memory matters here: the opponent leaves the field of view all the time.

**The school** (`src/train.rs`). Evolution strategies with mirrored pairs, rank shaping and Adam. Opponents are hand-written scripts and past versions of the robot itself. Every match draws new masses, grip, motor strength, battery and sensor noise, so the brain cannot memorize one exact robot. Mirrored pairs see the same matches, which removes most of the luck from the comparison.

A worker receives the packed trainer and a candidate number and nothing else: the candidate's weights and its matches are derived from the seed. Results do not depend on how many threads you have.

## Results

Champion shipped with the page, on 1,000 matches per opponent that were not used for training or for choosing it. Both robots have randomized bodies, so part of the losses are fights against a stronger machine.

| Opponent | Wins | Draws | Losses |
| --- | --- | --- | --- |
| Parked box | 1000 | 0 | 0 |
| Wanderer, avoids the border | 905 | 90 | 5 |
| Hunter, searches, aims and charges | 692 | 33 | 275 |

The hunter has the same body, the same sensors and a decent hand-written strategy, so it is a hard baseline. Three independent trainings ended between 67% and 69% against it.

These numbers come from `cargo run --release -- --seed 1 --generations 500 --pairs 64 --matches 10`, which took about two minutes on a laptop with other work running.

## On the robot

```c
#include "brain.h"

void setup() {
  // largest difference between this chip and the simulator, on a recorded sequence
  if (dojo_selftest() > 1e-3f) halt();
  dojo_reset();
}

// call at 50 Hz
void control(void) {
  float in[DOJO_INPUTS];
  float motor[DOJO_OUTPUTS];
  read_sensors(in);          // order and units are documented in brain.h
  dojo_step(in, motor);      // -1 to 1, left and right
  drive(motor[0], motor[1]);
}
```

CI compiles the exported C with a C compiler and compares it with the Rust network.

## Honest limits

- It has **not been tested on a physical robot yet**. The exported code is checked; the match between simulator and reality is not.
- The world is 2D. The ramp is modelled as weight transfer, not as real lifting.
- The parameters are typical values for a robot of about 20 × 16 cm, not measurements.

## Run it

```sh
cargo test --release                 # physics, learning and the C export
cargo run --release -- --generations 200 --header brain.h
./web/build.sh && python3 -m http.server -d web/dist
```

Training from the command line uses every core and is faster than the page. `--out album.bin` saves the snapshots that the page's slider shows.

MIT. The Archivo font has its own license, in `web/site/archivo.LICENSE.txt`.
