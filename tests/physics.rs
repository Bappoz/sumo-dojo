use dojo::math::{v2, V2};
use dojo::robot::{Build, Robot, HALF_LENGTH, HALF_WIDTH, TOF_RANGE, WHEEL_RADIUS};
use dojo::world::{find_contact, Outcome, World, ARENA_HALF};

fn stage(a: (V2, f32), b: (V2, f32)) -> World {
    let mut w = World::new(1, 0.0, 30.0);
    let quiet = Build {
        noise: 0.0,
        ..Build::default()
    };
    w.robots = [Robot::new(quiet, a.0, a.1), Robot::new(quiet, b.0, b.1)];
    w
}

const FAR: (V2, f32) = (v2(-0.9, -0.9), 0.0);

#[test]
fn drives_straight_and_never_beats_the_wheels() {
    let mut w = stage((v2(-0.9, 0.0), 0.0), FAR);
    let mut top = 0.0f32;
    for _ in 0..50 {
        w.step([[1.0, 1.0], [0.0; 2]]);
        let r = &w.robots[0];
        top = top.max(r.vel.x);
        assert!(r.vel.x <= r.wheels[0] * WHEEL_RADIUS + 1e-3);
        assert!(
            r.pos.y.abs() < 1e-3 && r.yaw.abs() < 1e-3,
            "drifted to {:?}",
            r.pos
        );
    }
    let limit = Build::default().no_load * WHEEL_RADIUS;
    assert!(
        top > 0.85 * limit && top <= limit,
        "top speed {top} of {limit}"
    );
}

#[test]
fn opposite_wheels_spin_in_place() {
    let mut w = stage((v2(0.0, 0.0), 0.0), FAR);
    for _ in 0..25 {
        w.step([[-0.6, 0.6], [0.0; 2]]);
    }
    let r = &w.robots[0];
    assert!(r.spin > 2.0, "spin {}", r.spin);
    assert!(r.pos.len() < 0.01);
}

#[test]
fn a_still_robot_stays_still() {
    let mut w = stage((v2(0.1, 0.2), 0.7), FAR);
    for _ in 0..200 {
        w.step([[0.0; 2]; 2]);
    }
    assert!((w.robots[0].pos - v2(0.1, 0.2)).len() < 1e-4);
}

#[test]
fn bodies_do_not_pass_through_each_other() {
    for angle in [0.0f32, 0.4, 0.8, 1.57] {
        let mut w = stage(
            (v2(-0.4, 0.02), 0.0),
            (v2(0.3, 0.0), std::f32::consts::PI + angle),
        );
        for _ in 0..150 {
            w.step([[1.0, 1.0], [1.0, 1.0]]);
            if let Some(c) = find_contact(&w.robots[0], &w.robots[1]) {
                assert!(c.depth < 0.012, "overlap {} at angle {angle}", c.depth);
                assert!(c.normal.dot(w.robots[1].pos - w.robots[0].pos) > 0.0);
            }
            let speed = w.robots.iter().map(|r| r.vel.len()).fold(0.0, f32::max);
            assert!(speed < 2.0, "contact added energy: {speed}");
        }
    }
}

#[test]
fn pushing_a_parked_robot_wins() {
    let mut w = stage((v2(0.0, 0.0), 0.0), (v2(0.5, 0.0), 1.57));
    while w.step([[1.0, 1.0], [0.0; 2]]) == Outcome::Running {}
    assert_eq!(w.outcome, Outcome::Win(0));
}

#[test]
fn the_ramp_takes_weight_off_a_flank_but_not_off_a_nose() {
    let lifted = |yaw: f32| {
        let mut w = stage((v2(-0.2, 0.0), 0.0), (v2(0.05, 0.0), yaw));
        for _ in 0..20 {
            w.step([[1.0, 1.0], [0.0; 2]]);
        }
        w.robots[1].load
    };
    assert!(lifted(1.57) < 0.75);
    assert!((lifted(std::f32::consts::PI) - 1.0).abs() < 0.02);
}

#[test]
fn leaving_the_ring_loses() {
    let mut w = stage((v2(1.0, 0.0), 0.0), FAR);
    while w.step([[1.0, 1.0], [0.0; 2]]) == Outcome::Running {}
    assert_eq!(w.outcome, Outcome::Win(1));
    assert!(w.robots[0].pos.x > ARENA_HALF);
}

#[test]
fn sensors_see_what_is_there() {
    let mut w = stage((v2(-0.4, 0.0), 0.0), (v2(0.4, 0.0), 0.0));
    for _ in 0..10 {
        w.step([[0.0; 2]; 2]);
    }
    let real = 0.8 - 0.081 - HALF_LENGTH;
    let r = w.reading(0);
    assert!((r.tof[2] - real).abs() < 0.01, "{} vs {real}", r.tof[2]);
    assert_eq!(r.tof[0], TOF_RANGE);
    assert_eq!(
        w.reading(1).tof,
        [TOF_RANGE; 5],
        "the other one is looking away"
    );
    assert_eq!(r.line, [0.0; 3]);

    let mut w = stage((v2(0.9, 0.0), 0.0), FAR);
    w.step([[0.0; 2]; 2]);
    assert_eq!(
        w.reading(0).line,
        [1.0, 1.0, 0.0],
        "front on white, back on black"
    );
}

#[test]
fn a_ray_hits_the_box_where_geometry_says() {
    let r = Robot::new(Build::default(), v2(0.0, 0.0), std::f32::consts::FRAC_PI_2);
    assert!((r.hit(v2(-1.0, 0.0), v2(1.0, 0.0)) - (1.0 - HALF_WIDTH)).abs() < 1e-4);
    assert_eq!(r.hit(v2(-1.0, 0.5), v2(1.0, 0.0)), f32::INFINITY);
    assert_eq!(r.hit(v2(-1.0, 0.0), v2(-1.0, 0.0)), f32::INFINITY);
}

#[test]
fn the_same_seed_gives_the_same_match() {
    let run = |seed| {
        let mut w = World::new(seed, 1.0, 5.0);
        for i in 0..200 {
            w.step([[0.8, 0.6], [(i as f32 * 0.1).sin(), 0.5]]);
        }
        (w.robots[0].pos, w.robots[1].yaw, w.robots[0].reading)
    };
    assert_eq!(run(9), run(9));
    assert_ne!(run(9), run(10));
}

#[test]
fn bad_commands_do_not_break_the_ring() {
    let mut w = World::new(3, 1.0, 5.0);
    for _ in 0..100 {
        w.step([[f32::NAN, f32::INFINITY], [9e9, -9e9]]);
    }
    assert!(w
        .robots
        .iter()
        .all(|r| r.pos.len().is_finite() && r.spin.is_finite()));
}
