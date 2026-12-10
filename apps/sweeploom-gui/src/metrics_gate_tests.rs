use super::*;

const POWERS: [PowerMode; 3] = [PowerMode::High, PowerMode::Balanced, PowerMode::Low];

#[test]
fn the_interval_table_holds_for_every_level_and_power() {
    let want = [
        (Level::Live, [1, 1, 2]),
        (Level::Visible, [1, 3, 8]),
        (Level::Background, [60, 60, 120]),
    ];
    for (level, secs) in want {
        for (power, secs) in POWERS.into_iter().zip(secs) {
            let gate = Gate::new();
            gate.set_power(power);
            let t0 = Instant::now();
            for who in [Who::Host, Who::Disks] {
                gate.want_at(who, level, t0);
                assert_eq!(
                    gate.interval_at(who, t0),
                    Some(Duration::from_secs(secs)),
                    "{who:?} {level:?} {power:?}"
                );
                assert_eq!(table(level, power), Duration::from_secs(secs));
            }
        }
    }
}

#[test]
fn a_want_expires_after_two_seconds_unless_renewed() {
    let gate = Gate::new();
    let t0 = Instant::now();
    gate.want_at(Who::Host, Level::Live, t0);
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    assert_eq!(
        gate.interval_at(Who::Host, at(1_900)),
        Some(Duration::from_secs(1))
    );
    assert_eq!(
        gate.interval_at(Who::Host, at(2_100)),
        Some(Duration::from_secs(60)),
        "falls back to Background"
    );
    gate.want_at(Who::Host, Level::Live, at(1_900));
    assert_eq!(
        gate.interval_at(Who::Host, at(3_800)),
        Some(Duration::from_secs(1)),
        "renewed"
    );
    gate.want_at(Who::Host, Level::Visible, at(3_850));
    assert_eq!(
        gate.interval_at(Who::Host, at(3_850)),
        Some(Duration::from_secs(1)),
        "the higher level wins"
    );
    assert_eq!(
        gate.interval_at(Who::Disks, at(3_850)),
        Some(Duration::from_secs(60)),
        "each recorder has its own wants"
    );
}

#[test]
fn hidden_pauses_unless_history_is_kept_and_volumes_never_read_while_hidden() {
    let gate = Gate::new();
    assert_eq!(gate.interval(Who::Volumes), Some(VOLUMES_EVERY));
    gate.set_hidden(true);
    assert_eq!(
        gate.interval(Who::Host),
        Some(Duration::from_secs(60)),
        "history is kept while hidden by default"
    );
    assert_eq!(
        gate.interval(Who::Volumes),
        None,
        "tray deep idle reads no volumes"
    );
    gate.set_background(false);
    assert_eq!(gate.interval(Who::Host), None);
    assert_eq!(gate.interval(Who::Disks), None);
    gate.set_hidden(false);
    assert_eq!(
        gate.interval(Who::Host),
        Some(Duration::from_secs(60)),
        "shown elsewhere is Background"
    );
}

#[test]
fn wait_returns_true_after_the_interval_and_false_on_cancel() {
    let gate = Gate::new();
    gate.set_power(PowerMode::High);
    gate.want(Who::Disks, Level::Live);
    let started = Instant::now();
    assert!(gate.wait(Who::Disks, &|| false));
    assert!(
        started.elapsed() >= Duration::from_millis(990)
            && started.elapsed() < Duration::from_secs(3)
    );
    assert!(
        !gate.wait(Who::Disks, &|| true),
        "the caller's own flag ends the wait"
    );
    assert_eq!(gate.waiters(), 0);
}

#[test]
fn stop_wakes_a_paused_waiter_at_once() {
    let gate = Gate::new();
    gate.set_hidden(true);
    gate.set_background(false);
    let waiter = gate.clone();
    let handle = std::thread::spawn(move || waiter.wait(Who::Host, &|| false));
    for _ in 0..200 {
        if gate.waiters() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(gate.waiters(), 1);
    let stopped = Instant::now();
    gate.stop();
    assert!(!handle.join().unwrap());
    assert!(
        stopped.elapsed() < Duration::from_millis(400),
        "{:?}",
        stopped.elapsed()
    );
    assert!(gate.stopping());
    assert!(
        !gate.wait(Who::Host, &|| false),
        "after stop every wait returns false at once"
    );
}

#[test]
fn a_level_change_shortens_a_running_wait() {
    let gate = Gate::new();
    let waiter = gate.clone();
    let started = Instant::now();
    let handle = std::thread::spawn(move || waiter.wait(Who::Host, &|| false));
    std::thread::sleep(Duration::from_millis(100));
    gate.set_power(PowerMode::High);
    gate.want(Who::Host, Level::Live);
    assert!(handle.join().unwrap());
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "a 60 s wait became a 1 s wait"
    );
}
