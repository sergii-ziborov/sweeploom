use super::*;

/// Bytes are additive, `avg` is weighted by seconds, `peak` is a maximum.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct P {
    at: u32,
    secs: u16,
    spread: bool,
    bytes: u64,
    avg: f32,
    peak: f32,
}

impl Record for P {
    const SIZE: usize = 24;
    const KIND: u16 = 1;

    fn at(&self) -> u32 {
        self.at
    }

    fn write(&self, out: &mut [u8]) {
        out[..4].copy_from_slice(&self.at.to_le_bytes());
    }

    fn read(bytes: &[u8]) -> Self {
        Self {
            at: u32::from_le_bytes(bytes[..4].try_into().unwrap()),
            ..Self::default()
        }
    }
}

impl Fold for P {
    fn fold(&mut self, o: &Self) {
        let total = f32::from(self.secs) + f32::from(o.secs);
        if total > 0.0 {
            self.avg = (self.avg * f32::from(self.secs) + o.avg * f32::from(o.secs)) / total;
        }
        self.secs += o.secs;
        self.bytes += o.bytes;
        self.peak = self.peak.max(o.peak);
        self.spread |= o.spread;
    }

    fn covered(&self) -> u16 {
        self.secs
    }

    fn empty_at(at: u32) -> Self {
        Self {
            at,
            ..Self::default()
        }
    }

    fn part(&self, at: u32, secs: u16) -> Self {
        let share = f64::from(secs) / f64::from(self.secs.max(1));
        Self {
            at,
            secs,
            bytes: (self.bytes as f64 * share).round() as u64,
            ..*self
        }
    }

    fn set_spread(&mut self) {
        self.spread = true;
    }
}

fn point(end: u32, secs: u16, bytes: u64, avg: f32, peak: f32) -> P {
    P {
        at: end,
        secs,
        spread: false,
        bytes,
        avg,
        peak,
    }
}

const T0: u32 = 1_800_000_000; // an hour boundary (1_800_000_000 is divisible by 3600)

fn tiered() -> Tiered<P> {
    Tiered::new(120, 1440, 672)
}

#[test]
fn points_inside_one_minute_fold_into_one_record_with_weighted_averages() {
    let mut t = tiered();
    assert_eq!(
        t.push(point(T0 + 20, 10, 100, 10.0, 12.0), 10.0),
        Pushed::Folded
    );
    t.push(point(T0 + 50, 30, 300, 30.0, 40.0), 30.0);
    assert_eq!(t.fast.len(), 2);
    assert_eq!(t.minute.len(), 1);
    let m = t.minute.iter().next().unwrap();
    assert_eq!((m.at, m.secs, m.bytes), (T0, 40, 400));
    assert!(
        (m.avg - 25.0).abs() < 1e-3,
        "weighted by seconds: {}",
        m.avg
    );
    assert_eq!(m.peak, 40.0);
}

#[test]
fn a_ninety_second_interval_is_split_across_the_minutes_it_covers() {
    let mut t = tiered();
    // 90 s ending 30 s into minute 2: 30 s in minute 0... no: covers [T0+30, T0+120).
    t.push(point(T0 + 120, 90, 900, 50.0, 80.0), 90.0);
    let minutes: Vec<_> = t.minute.iter().map(|m| (m.at, m.secs, m.bytes)).collect();
    assert_eq!(minutes, [(T0, 30, 300), (T0 + 60, 60, 600)]);
    assert_eq!(t.hour.len(), 1);
    assert_eq!(t.hour.iter().next().unwrap().bytes, 900);
}

#[test]
fn a_ten_minute_interval_is_spread_and_flagged() {
    let mut t = tiered();
    assert_eq!(
        t.push(point(T0 + 660, 600, 6000, 20.0, 20.0), 600.0),
        Pushed::Spread
    );
    assert_eq!(t.minute.len(), 10);
    assert!(
        t.minute
            .iter()
            .all(|m| m.spread && m.secs == 60 && m.bytes == 600)
    );
}

#[test]
fn a_twenty_minute_interval_is_a_gap_and_nothing_else() {
    let mut t = tiered();
    t.push(point(T0 + 30, 30, 10, 1.0, 1.0), 30.0);
    assert_eq!(
        t.push(point(T0 + 1260, 1200, 99, 5.0, 5.0), 1200.0),
        Pushed::Gap
    );
    assert_eq!(t.fast.len(), 1, "the dropped point is not live data");
    let gap = t.minute.iter().last().unwrap();
    assert_eq!(
        (gap.at, gap.secs, gap.bytes),
        (T0 + 1260 - (T0 + 1260) % 60, 0, 0)
    );
    assert_eq!(t.minute.iter().map(|m| m.bytes).sum::<u64>(), 10);
}

#[test]
fn a_counter_reset_the_caller_found_becomes_a_gap_a_later_point_can_fill() {
    let mut t = tiered();
    t.gap(T0 + 100);
    assert_eq!(t.minute.iter().last().unwrap().secs, 0);
    t.push(point(T0 + 110, 20, 40, 3.0, 3.0), 20.0);
    let m = t.minute.iter().last().unwrap();
    assert_eq!((m.at, m.secs, m.bytes), (T0 + 60, 20, 40));
    assert_eq!(t.minute.len(), 1);
}

#[test]
fn a_clock_set_back_five_minutes_closes_the_bucket_and_recording_continues() {
    let mut t = tiered();
    t.push(point(T0 + 600, 30, 10, 1.0, 1.0), 30.0);
    t.push(point(T0 + 300, 30, 20, 2.0, 2.0), 30.0);
    let at: Vec<_> = t.minute.iter().map(|m| m.at).collect();
    assert_eq!(
        at,
        [T0 + 540, T0 + 240],
        "insertion order: charts sort by time"
    );
    t.push(point(T0 + 330, 30, 5, 2.0, 2.0), 30.0);
    assert_eq!(t.minute.len(), 3);
}

#[test]
fn a_hour_record_equals_the_fold_of_its_minutes_and_hours_roll_over() {
    let mut t = tiered();
    for step in 1..=125_u32 {
        let end = T0 + step * 30;
        t.push(point(end, 30, 30, step as f32, step as f32 * 2.0), 30.0);
    }
    assert_eq!(t.hour.len(), 2, "125 half-minutes cross an hour boundary");
    let first_hour = t.hour.iter().next().unwrap();
    let mut folded = P::empty_at(first_hour.at);
    t.minute
        .iter()
        .filter(|m| m.at < T0 + 3600)
        .for_each(|m| folded.fold(m));
    assert_eq!(
        (first_hour.secs, first_hour.bytes),
        (folded.secs, folded.bytes)
    );
    assert!((first_hour.avg - folded.avg).abs() < 1e-2);
    assert_eq!(first_hour.peak, folded.peak);
}
