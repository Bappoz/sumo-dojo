//! Turns a trained network into one dependency-free C header for the robot's firmware.

use crate::policy::{Net, HIDDEN, INPUTS, OUTPUTS, PARAMS};
use crate::rng::Rng;
use crate::robot::{LINE_COUNT, TOF_COUNT};
use std::fmt::Write;

const CHECKS: usize = 6;

pub fn header(weights: &[f32]) -> String {
    assert_eq!(weights.len(), PARAMS);
    let mut out = String::with_capacity(24_000);
    let _ = write!(
        out,
        "/* Brain trained in sumo-dojo. {PARAMS} weights, {} bytes of flash.\n\
         \n\
         Call dojo_step() 50 times per second:\n\
         \n\
         float in[DOJO_INPUTS] = {{\n\
         \x20 1 - d/1.6 for each distance sensor in metres, left to right (0 when nothing is seen),\n\
         \x20 1 on the white border and 0 on black: front left, front right, back,\n\
         \x20 yaw rate in rad/s divided by 10, positive to the left (dojo_step limits it to 1),\n\
         \x20 motor current over stall current: left, right,\n\
         \x20 the last two outputs (dojo_step fills these in)\n\
         }};\n\
         \n\
         out[0] and out[1] are the left and right motor commands, from -1 to 1.\n\
         Call dojo_reset() before each match and dojo_selftest() once at boot:\n\
         it returns the largest error against the simulator and should stay below 0.001. */\n\
         #ifndef DOJO_BRAIN_H\n#define DOJO_BRAIN_H\n#include <math.h>\n\n\
         #define DOJO_INPUTS {INPUTS}\n#define DOJO_HIDDEN {HIDDEN}\n#define DOJO_OUTPUTS {OUTPUTS}\n#define DOJO_GYRO {}\n\n",
        PARAMS * 4,
        TOF_COUNT + LINE_COUNT,
    );
    table(&mut out, "dojo_weights", weights);
    out.push_str(
        "static float dojo_memory[DOJO_HIDDEN];\nstatic float dojo_last[DOJO_OUTPUTS];\n\n\
static void dojo_reset(void) {
  for (int i = 0; i < DOJO_HIDDEN; i++) dojo_memory[i] = 0.0f;
  for (int i = 0; i < DOJO_OUTPUTS; i++) dojo_last[i] = 0.0f;
}

static void dojo_step(float in[DOJO_INPUTS], float out[DOJO_OUTPUTS]) {
  if (in[DOJO_GYRO] > 1) in[DOJO_GYRO] = 1;
  if (in[DOJO_GYRO] < -1) in[DOJO_GYRO] = -1;
  const float *w = dojo_weights;
  float next[DOJO_HIDDEN];
  for (int i = 0; i < DOJO_OUTPUTS; i++) in[DOJO_INPUTS - DOJO_OUTPUTS + i] = dojo_last[i];
  for (int h = 0; h < DOJO_HIDDEN; h++) {
    float sum = w[DOJO_INPUTS + DOJO_HIDDEN];
    for (int i = 0; i < DOJO_INPUTS; i++) sum += w[i] * in[i];
    for (int i = 0; i < DOJO_HIDDEN; i++) sum += w[DOJO_INPUTS + i] * dojo_memory[i];
    next[h] = tanhf(sum);
    w += DOJO_INPUTS + DOJO_HIDDEN + 1;
  }
  for (int h = 0; h < DOJO_HIDDEN; h++) dojo_memory[h] = next[h];
  for (int o = 0; o < DOJO_OUTPUTS; o++) {
    float sum = w[DOJO_HIDDEN];
    for (int h = 0; h < DOJO_HIDDEN; h++) sum += w[h] * next[h];
    out[o] = dojo_last[o] = tanhf(sum);
    w += DOJO_HIDDEN + 1;
  }
}

",
    );
    // a short recorded run, so the firmware can prove it computes the same thing
    let mut rng = Rng::new(7);
    let mut net = Net::new(weights.to_vec());
    let (mut inputs, mut outputs) = (Vec::new(), Vec::new());
    for _ in 0..CHECKS {
        let mut x = [0.0; INPUTS];
        for v in &mut x[..INPUTS - OUTPUTS] {
            *v = rng.range(-1.0, 1.0);
        }
        x[INPUTS - OUTPUTS..].copy_from_slice(&net.last);
        inputs.extend(x);
        outputs.extend(net.forward(&x));
    }
    table(&mut out, "dojo_check_in", &inputs);
    table(&mut out, "dojo_check_out", &outputs);
    let _ = write!(
        out,
        "static float dojo_selftest(void) {{
  float worst = 0.0f, in[DOJO_INPUTS], got[DOJO_OUTPUTS];
  dojo_reset();
  for (int k = 0; k < {CHECKS}; k++) {{
    for (int i = 0; i < DOJO_INPUTS; i++) in[i] = dojo_check_in[k * DOJO_INPUTS + i];
    dojo_step(in, got);
    for (int o = 0; o < DOJO_OUTPUTS; o++) {{
      float error = fabsf(got[o] - dojo_check_out[k * DOJO_OUTPUTS + o]);
      if (error > worst) worst = error;
    }}
  }}
  dojo_reset();
  return worst;
}}

#endif
"
    );
    out
}

fn table(out: &mut String, name: &str, values: &[f32]) {
    let _ = write!(out, "static const float {name}[{}] = {{", values.len());
    for (i, v) in values.iter().enumerate() {
        out.push_str(if i % 8 == 0 { "\n  " } else { " " });
        // nine digits bring every f32 back exactly
        let _ = write!(out, "{v:.8e}f,");
    }
    out.push_str("\n};\n\n");
}
