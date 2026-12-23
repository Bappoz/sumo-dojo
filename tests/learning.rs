use dojo::export::header;
use dojo::policy::PARAMS;
use dojo::train::{exam, Rival, Trainer};
use std::process::Command;

#[test]
fn candidates_are_mirrored_around_the_center() {
    let t = Trainer::new(4);
    let (a, b) = (t.candidate(6), t.candidate(7));
    for i in 0..PARAMS {
        assert!(((a[i] + b[i]) / 2.0 - t.center[i]).abs() < 1e-6);
    }
    assert_ne!(t.candidate(6), t.candidate(8));
}

#[test]
fn a_worker_scores_exactly_like_the_trainer() {
    let mut t = Trainer::new(u64::MAX - 5);
    t.config.pairs = 4;
    t.config.matches = 2;
    t.config.league_every = 1;
    t.reward.caution = 0.9;
    let scores: Vec<f32> = (0..t.candidates()).map(|i| t.score(i)).collect();
    t.update(&scores);
    let worker = Trainer::unpack(&t.pack()).expect("valid pack");
    assert_eq!(worker.league.len(), 1);
    for i in 0..t.candidates() {
        assert_eq!(worker.score(i).to_bits(), t.score(i).to_bits());
    }
    assert!(Trainer::unpack(&t.pack()[1..]).is_none());
    assert!(Trainer::unpack(&[]).is_none());
}

/// The claim of the whole project, small enough to run on every push.
#[test]
fn it_learns_to_push_a_parked_robot() {
    let mut t = Trainer::new(1);
    t.config.pairs = 24;
    let before = exam(&t.center, &Rival::Script(0), 40, 0);
    for _ in 0..30 {
        let next = std::sync::atomic::AtomicUsize::new(0);
        let n = t.candidates();
        let mut scores = vec![0.0; n];
        let parts = std::thread::scope(|s| {
            let handles: Vec<_> = (0..4)
                .map(|_| {
                    s.spawn(|| {
                        let mut mine = Vec::new();
                        loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if i >= n {
                                return mine;
                            }
                            mine.push((i, t.score(i)));
                        }
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap())
                .collect::<Vec<_>>()
        });
        for (i, s) in parts {
            scores[i] = s;
        }
        t.update(&scores);
    }
    let after = exam(&t.center, &Rival::Script(0), 40, 0);
    assert!(
        after[0] >= 28 && after[0] > before[0] + 10,
        "before {before:?}, after {after:?}"
    );
}

/// Compiles `main` together with the exported header and returns the numbers it prints.
fn run_c(name: &str, weights: &[f32], main: &str) -> Vec<f32> {
    let dir = std::env::temp_dir().join(format!("dojo-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("brain.h"), header(weights)).unwrap();
    std::fs::write(dir.join("main.c"), main).unwrap();
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let built = Command::new(cc)
        .args([
            "-std=c99", "-Wall", "-Wextra", "-Werror", "-O2", "main.c", "-lm", "-o", "main",
        ])
        .current_dir(&dir)
        .output()
        .expect("a C compiler");
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let run = Command::new(dir.join("main")).output().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    String::from_utf8_lossy(&run.stdout)
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect()
}

/// Compiles the exported header with a C compiler and runs its own self-test.
#[test]
fn the_exported_brain_computes_the_same_in_c() {
    let main = "#include <stdio.h>\n#include \"brain.h\"\nint main(void) { printf(\"%g\", dojo_selftest()); return 0; }\n";
    let worst = run_c("selftest", &Trainer::new(3).candidate(1), main)[0];
    assert!(worst < 1e-4, "largest error {worst}");
}

/// The firmware may spin faster than the simulator's gyro range: both sides must clip alike.
#[test]
fn the_exported_brain_limits_the_gyro_like_the_simulator() {
    use dojo::policy::{encode, Net};
    use dojo::robot::Reading;
    let weights = Trainer::new(3).candidate(1);
    let reading = Reading {
        yaw_rate: 11.0,
        ..Reading::default()
    };
    let x = encode(&reading, [0.0; 2]);
    let expected = Net::new(weights.clone()).forward(&x);
    let mut raw = x;
    raw[dojo::robot::TOF_COUNT + dojo::robot::LINE_COUNT] = 1.1;
    let list = raw.map(|v| format!("{v:.8e}f")).join(",");
    let main = format!(
        "#include <stdio.h>\n#include \"brain.h\"\nint main(void) {{ float in[] = {{{list}}}, out[2]; dojo_reset(); dojo_step(in, out); printf(\"%.9g %.9g %g\", out[0], out[1], dojo_selftest()); return 0; }}\n"
    );
    let out = run_c("gyro", &weights, &main);
    for (got, want) in out.iter().zip(expected) {
        assert!((got - want).abs() < 1e-5, "{out:?} against {expected:?}");
    }
}

/// A resumed robot has a new optimizer, so its first step is as careful as a new robot's.
#[test]
fn resuming_does_not_double_the_first_step() {
    let step = |generation: usize| {
        let mut t = Trainer::resume(1, vec![0.0; PARAMS], generation);
        t.config.pairs = 4;
        t.config.decay = 0.0;
        // same noise and same learning rate schedule: only the optimizer age may differ
        t.update(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
        let cool = 1.0 / (1.0 + (generation + 1) as f32 / 1000.0);
        t.center.iter().map(|w| w.abs()).fold(0.0, f32::max) / cool
    };
    assert!((step(0) - step(500)).abs() < 1e-4);
}

#[test]
#[should_panic(expected = "teaches nothing")]
fn a_generation_without_variation_is_refused() {
    let mut t = Trainer::new(1);
    t.config.pairs = 1;
    t.config.sigma = 0.0;
    t.update(&[0.0, 1.0]);
}
