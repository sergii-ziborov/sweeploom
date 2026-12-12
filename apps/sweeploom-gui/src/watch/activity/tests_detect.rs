//! Detection on synthetic series (C.2 activity tests 1-5 and 10): 30-s points, seeded noise.

use super::super::baseline::{MetricBase, learn, pick};
use super::*;

const SLOT: usize = 2;
const T: f32 = 4.0;

/// Seeded LCG with Box-Muller normals.
struct Lcg(u64);

impl Lcg {
    fn unit(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 40) as f32 + 0.5) / (1u64 << 24) as f32
    }
    fn normal(&mut self) -> f32 {
        let (a, b) = (self.unit(), self.unit());
        (-2.0 * a.ln()).sqrt() * (std::f32::consts::TAU * b).cos()
    }
    fn lognormal(&mut self, typical: f32, sigma: f32) -> f32 {
        typical * (sigma * self.normal()).exp()
    }
}

/// One app and metric, judged point by point as `Brain::metrics` does.
struct Sim {
    base: MetricBase,
    track: Track,
    hist: Vec<f32>,
    n: u64,
    slot: usize,
}

impl Sim {
    fn new() -> Self {
        Self {
            base: MetricBase::default(),
            track: Track::default(),
            hist: Vec::new(),
            n: 0,
            slot: SLOT,
        }
    }

    fn step(&mut self, x: f32) -> Option<Hit> {
        self.n += 1;
        let now_ms = 1_800_000_000_000 + self.n * 30_000;
        self.hist.push(x);
        let tail = &self.hist[self.hist.len().saturating_sub(TREND_POINTS)..];
        let bucket = pick(&self.base, self.slot).copied();
        let ask = Ask {
            x,
            hist: tail,
            base: bucket.as_ref(),
            s: 2.0,
            floor: 20.0,
            learn_floor: Some(200.0),
            sens: (4.0, 5.0),
            escalated: false,
            trend: true,
            horizon: 4.0,
            now_ms,
        };
        let (hit, over) = judge(&mut self.track, &ask);
        if !over {
            learn(&mut self.base, self.slot, y_of(x, 2.0), now_ms);
        }
        hit.filter(|h| allowed(&mut self.track, h, now_ms))
    }

    /// Steps until the end, returning the index and kind of every hit.
    fn run(&mut self, xs: impl IntoIterator<Item = f32>) -> Vec<(usize, Hit)> {
        let mut out = Vec::new();
        for (at, x) in xs.into_iter().enumerate() {
            if let Some(hit) = self.step(x) {
                out.push((at, hit));
            }
        }
        out
    }

    fn learned(seed: u64) -> (Self, Lcg) {
        let mut sim = Self::new();
        let mut rng = Lcg(seed);
        let quiet: Vec<f32> = (0..80).map(|_| rng.lognormal(T, 0.3)).collect();
        assert!(sim.run(quiet).is_empty());
        (sim, rng)
    }
}

fn is_spike(hit: &Hit) -> bool {
    matches!(hit, Hit::Spike { .. })
}

#[test]
fn steady_noise_for_six_hours_raises_nothing_in_99_5_percent_of_series() {
    let mut noisy = 0;
    for seed in 0..2000 {
        let mut sim = Sim::new();
        let mut rng = Lcg(seed * 7919 + 1);
        let hits = sim.run((0..720).map(|_| rng.lognormal(T, 0.35)));
        noisy += usize::from(!hits.is_empty());
    }
    assert!(
        noisy * 200 <= 2000,
        "{noisy} of 2000 series raised an alert"
    );
}

#[test]
fn a_step_to_ten_times_fires_within_two_points_and_forty_times_within_one() {
    let (mut sim, _) = Sim::learned(11);
    let hits = sim.run([10.0 * T, 10.0 * T, 10.0 * T]);
    assert_eq!(hits.first().map(|h| h.0), Some(1), "{hits:?}");
    assert!(matches!(
        hits[0].1,
        Hit::Spike {
            fast: false,
            learning: false,
            ..
        }
    ));
    let (mut sim, _) = Sim::learned(12);
    let hits = sim.run([40.0 * T]);
    assert!(
        matches!(hits.first(), Some((0, Hit::Spike { fast: true, .. }))),
        "{hits:?}"
    );
    if let Some((_, Hit::Spike { typical, z, .. })) = hits.first() {
        assert!(
            (*typical - T).abs() < 1.5 && *z > 4.0,
            "typical {typical}, z {z}"
        );
    }
}

#[test]
fn an_exponential_ramp_warns_at_least_two_points_before_the_spike() {
    let (mut sim, _) = Sim::learned(13);
    let hits = sim.run((1..30).map(|k| T * 1.15_f32.powi(k)));
    let trend = hits
        .iter()
        .find(|h| matches!(h.1, Hit::Trend { .. }))
        .map(|h| h.0);
    let spike = hits.iter().find(|h| is_spike(&h.1)).map(|h| h.0);
    let (Some(trend), Some(spike)) = (trend, spike) else {
        panic!("trend and spike expected: {hits:?}");
    };
    assert!(trend + 2 <= spike, "trend {trend}, spike {spike}");
    let spike_ms = 1_800_000_000_000 + (80 + spike as u64 + 1) * 30_000;
    assert!(
        warned(&sim.track, spike_ms).is_some(),
        "the spike names the early warning"
    );
}

#[test]
fn a_random_walk_without_drift_raises_no_trend() {
    for seed in 0..50 {
        let (mut sim, mut rng) = Sim::learned(100 + seed);
        let mut walk = 0.0_f32;
        let xs: Vec<f32> = (0..720)
            .map(|_| {
                walk = (walk + 0.02 * rng.normal()).clamp(-0.5, 0.5);
                rng.lognormal(T * walk.exp(), 0.3)
            })
            .collect();
        let hits = sim.run(xs);
        assert!(
            !hits.iter().any(|h| matches!(h.1, Hit::Trend { .. })),
            "seed {seed}: {hits:?}"
        );
    }
}

#[test]
fn a_slow_doubling_over_six_hours_does_not_hide_a_jump_to_twenty_times() {
    let (mut sim, mut rng) = Sim::learned(14);
    let ramp: Vec<f32> = (0..720)
        .map(|n| rng.lognormal(T * 2_f32.powf(n as f32 / 720.0), 0.2))
        .collect();
    let quiet = sim.run(ramp);
    assert!(!quiet.iter().any(|h| is_spike(&h.1)), "{quiet:?}");
    let hits = sim.run([20.0 * T, 20.0 * T]);
    assert!(hits.iter().any(|h| is_spike(&h.1)), "{hits:?}");
}

#[test]
fn a_night_workload_is_normal_at_night_and_a_spike_at_noon() {
    let mut sim = Sim::new();
    let mut rng = Lcg(5);
    sim.slot = 0;
    assert!(
        sim.run((0..80).map(|_| rng.lognormal(100.0, 0.2)))
            .is_empty()
    );
    sim.slot = 3;
    assert!(sim.run((0..80).map(|_| rng.lognormal(2.0, 0.2))).is_empty());
    sim.slot = 0;
    assert!(sim.run([100.0, 110.0, 95.0]).is_empty(), "night is learned");
    sim.slot = 3;
    let hits = sim.run([100.0, 110.0]);
    assert!(
        hits.iter().any(|h| is_spike(&h.1)),
        "noon is learned: {hits:?}"
    );
}

#[test]
fn learning_apps_need_the_learning_floor_and_an_escalator() {
    let ask = |x, escalated| Ask {
        x,
        hist: &[],
        base: None,
        s: 2.0,
        floor: 20.0,
        learn_floor: Some(200.0),
        sens: (4.0, 5.0),
        escalated,
        trend: true,
        horizon: 4.0,
        now_ms: 0,
    };
    let mut track = Track::default();
    assert_eq!(judge(&mut track, &ask(300.0, false)).0, None);
    let (hit, over) = judge(&mut track, &ask(300.0, true));
    assert!(
        over && hit.is_none(),
        "one point is not enough below 4x the floor"
    );
    assert!(matches!(
        judge(&mut track, &ask(300.0, true)).0,
        Some(Hit::Spike { learning: true, .. })
    ));
    let mut fresh = Track::default();
    assert!(
        judge(&mut fresh, &ask(900.0, true)).0.is_some(),
        "fast path"
    );
    let cpu = Ask {
        learn_floor: None,
        ..ask(5000.0, true)
    };
    assert_eq!(
        judge(&mut Track::default(), &cpu).0,
        None,
        "CPU never alone"
    );
}

#[test]
fn cooldown_and_no_trend_right_after_a_spike() {
    let mut track = Track::default();
    let spike = Hit::Spike {
        typical: 1.0,
        z: 5.0,
        fast: true,
        learning: false,
    };
    let trend = Hit::Trend {
        line: 20.0,
        typical: 1.0,
    };
    assert!(allowed(&mut track, &spike, 0));
    assert!(!allowed(&mut track, &spike, COOLDOWN_MS - 1));
    assert!(
        !allowed(&mut track, &trend, 60_000),
        "no trend while a spike is recent"
    );
    assert!(allowed(&mut track, &spike, COOLDOWN_MS));
    assert!(allowed(&mut track, &trend, 3 * COOLDOWN_MS));
    assert!(!allowed(&mut track, &trend, 3 * COOLDOWN_MS + 1));
    assert_eq!(warned(&track, 3 * COOLDOWN_MS + 5), Some(3 * COOLDOWN_MS));
}

#[test]
fn mann_kendall_and_theil_sen_on_known_series() {
    let up: Vec<f32> = (0..10).map(|n| n as f32).collect();
    assert_eq!(mann_kendall(&up), 45);
    assert!((theil_sen(&up) - 1.0).abs() < 1e-6);
    let flat = [1.0_f32; 10];
    assert_eq!(mann_kendall(&flat), 0);
    assert!(!climbing(&flat, 2.0, 4.0));
    assert!(climbing(&up, 12.0, 4.0) && !climbing(&up, 14.0, 4.0));
}
