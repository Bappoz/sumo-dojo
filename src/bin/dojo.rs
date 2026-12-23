//! Native trainer: same code as the page, all cores.
use dojo::policy::{Player, Script};
use dojo::train::{exam, play, Reward, Rival, Trainer};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const USAGE: &str = "\
Trains a sumo robot and measures it over 1000 matches per rival.

  --generations N   how long to train (100)
  --seed N          starting point of every random draw (1)
  --threads N       workers (8)
  --pairs N         mirrored candidates per generation
  --matches N       matches per candidate
  --sigma N         exploration, in thousandths (80)
  --rate N          learning rate, in thousandths (30)
  --out FILE        write the robot at several ages, as the page reads it
  --header FILE     write the champion as a C header";

fn exit(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(2)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{USAGE}");
        return;
    }
    for pair in args[1..].chunks(2) {
        if !USAGE.contains(&format!("  {} ", pair[0])) {
            exit(&format!("unknown option {}\n\n{USAGE}", pair[0]));
        }
        if pair.len() < 2 {
            exit(&format!("{} needs a value", pair[0]));
        }
    }
    let number = |name: &str, default: usize| match args.iter().position(|a| a == name) {
        None => default,
        Some(i) => args[i + 1]
            .parse()
            .unwrap_or_else(|_| exit(&format!("{name} needs a whole number"))),
    };
    let generations = number("--generations", 100);
    let threads = number("--threads", 8);
    let mut trainer = Trainer::new(number("--seed", 1) as u64);
    trainer.config.pairs = number("--pairs", trainer.config.pairs);
    trainer.config.matches = number("--matches", trainer.config.matches);
    trainer.config.sigma = number("--sigma", 80) as f32 / 1000.0;
    trainer.config.rate = number("--rate", 30) as f32 / 1000.0;
    if threads == 0 || trainer.config.pairs == 0 || trainer.config.matches == 0 {
        exit("--threads, --pairs and --matches must be at least 1");
    }
    if trainer.config.sigma == 0.0 {
        exit("--sigma must be at least 1 (thousandths)");
    }
    let start = Instant::now();
    let mut hunters = [
        Player::Script(Script::new(2, 0)),
        Player::Script(Script::new(2, 1)),
    ];
    let clock = Instant::now();
    for seed in 0..50 {
        play(&mut hunters, seed, 1.0, &Reward::default());
    }
    println!("match: {:.2} ms", clock.elapsed().as_secs_f32() * 20.0);
    // the history the page uses to show the same robot at different ages
    let mut album = vec![(0, trainer.center.clone())];
    let mut best: Option<(usize, usize, Vec<f32>)> = None;
    while trainer.generation < generations {
        let scores = parallel(trainer.candidates(), threads, |i| trainer.score(i));
        let mean = scores.iter().sum::<f32>() / scores.len() as f32;
        trainer.update(&scores);
        let g = trainer.generation;
        if g >= 200 && g.is_multiple_of(20) {
            // the champion is chosen on matches that are neither training nor the final exam
            let wins: usize = parallel(18, threads, |i| {
                exam(
                    &trainer.center,
                    &Rival::Script(if i % 3 == 0 { 1 } else { 2 }),
                    40,
                    900_000 + 40 * i as u64,
                )[0]
            })
            .into_iter()
            .sum();
            if best.as_ref().is_none_or(|(top, ..)| wins > *top) {
                best = Some((wins, g, trainer.center.clone()));
            }
        }
        if g == generations || (g >= 5 && g.is_multiple_of(5) && (g / 5).is_power_of_two()) {
            album.push((g, trainer.center.clone()));
        }
        if trainer.generation.is_multiple_of(20) {
            let tables = parallel(18, threads, |i| {
                exam(
                    &trainer.center,
                    &Rival::Script(i % 3),
                    13,
                    1000 * (i / 3) as u64,
                )
            });
            let mut total = [[0; 3]; 3];
            for (i, t) in tables.iter().enumerate() {
                for k in 0..3 {
                    total[i % 3][k] += t[k];
                }
            }
            println!(
                "gen {:4}  score {mean:+.3}  idle {:?}  wander {:?}  hunter {:?}  {:.0}s",
                trainer.generation,
                total[0],
                total[1],
                total[2],
                start.elapsed().as_secs_f32()
            );
        }
    }
    if let Some((_, generation, weights)) = best {
        album.retain(|(g, _)| *g < generation);
        album.push((generation, weights));
    }
    let champion = album.last().expect("at least generation 0").1.clone();
    for (name, kind) in [("idle", 0), ("wander", 1), ("hunter", 2)] {
        let tables = parallel(20, threads, |i| {
            exam(
                &champion,
                &Rival::Script(kind),
                50,
                2_000_000 + 50 * i as u64,
            )
        });
        let total = tables
            .iter()
            .fold([0; 3], |a, t| [a[0] + t[0], a[1] + t[1], a[2] + t[2]]);
        println!("final exam, 1000 matches, {name}: {total:?} wins, draws, losses");
    }
    if let Some(i) = args.iter().position(|a| a == "--out") {
        let mut bytes = (album.len() as u32).to_le_bytes().to_vec();
        for (generation, weights) in &album {
            bytes.extend((*generation as u32).to_le_bytes());
            bytes.extend(weights.iter().flat_map(|w| w.to_le_bytes()));
        }
        std::fs::write(&args[i + 1], bytes).expect("write album");
    }
    if let Some(i) = args.iter().position(|a| a == "--header") {
        std::fs::write(&args[i + 1], dojo::export::header(&champion)).expect("write header");
    }
}

fn parallel<T: Send + Clone + Default>(
    n: usize,
    threads: usize,
    job: impl Fn(usize) -> T + Sync,
) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let mut out = vec![T::default(); n];
    let parts = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut mine = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= n {
                            return mine;
                        }
                        mine.push((i, job(i)));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().expect("worker"))
            .collect::<Vec<_>>()
    });
    for (i, value) in parts.into_iter().flatten() {
        out[i] = value;
    }
    out
}
