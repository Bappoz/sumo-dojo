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

/// Compiles the exported header with a C compiler and runs its own self-test.
#[test]
fn the_exported_brain_computes_the_same_in_c() {
    let dir = std::env::temp_dir().join(format!("dojo-export-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("brain.h"), header(&Trainer::new(3).candidate(1))).unwrap();
    std::fs::write(
        dir.join("main.c"),
        "#include <stdio.h>\n#include \"brain.h\"\nint main(void) { printf(\"%g\", dojo_selftest()); return 0; }\n",
    )
    .unwrap();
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
    let worst: f32 = String::from_utf8_lossy(&run.stdout).parse().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(worst < 1e-4, "largest error {worst}");
}
