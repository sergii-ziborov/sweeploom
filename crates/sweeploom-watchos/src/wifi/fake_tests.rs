use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::*;

fn base() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

fn count(events: &[Stamped], pick: impl Fn(&Event) -> bool) -> usize {
    events.iter().filter(|s| pick(&s.event)).count()
}

#[test]
fn every_script_is_in_time_order() {
    for script in [
        win_drops,
        linux_unprot,
        linux_frames,
        mac_twin,
        roam_ok,
        sleep_ok,
    ] {
        let events = script(base());
        assert!(!events.is_empty());
        assert!(events.windows(2).all(|w| w[0].at <= w[1].at), "{events:?}");
    }
}

#[test]
fn the_scripts_have_the_shapes_the_judge_is_tested_with() {
    let drops = win_drops(base());
    assert_eq!(
        count(&drops, |e| matches!(
            e,
            Event::Disconnected {
                by_ap: None,
                os_code: Some(229_387),
                ..
            }
        )),
        3
    );
    let unprot = linux_unprot(base());
    assert_eq!(
        count(&unprot, |e| matches!(
            e,
            Event::Mgmt {
                unprotected_dropped: true,
                ..
            }
        )),
        3
    );
    assert!(unprot.last().unwrap().at <= base() + Duration::from_secs(60));
    let frames = linux_frames(base());
    assert_eq!(
        count(&frames, |e| matches!(
            e,
            Event::Disconnected {
                by_ap: Some(true),
                reason: Some(7),
                ..
            }
        )),
        4
    );
    let twin = mac_twin(base());
    let Event::Connected {
        bssid: Some(last),
        security,
        ..
    } = &twin.last().unwrap().event
    else {
        panic!("a script ends with the twin joining");
    };
    assert!(last.locally_administered() && *security == Security::Wpa2Personal);
    assert_eq!(
        count(&twin, |e| matches!(
            e,
            Event::Connected {
                security: Security::Wpa3Personal,
                ..
            }
        )),
        3
    );
    assert_eq!(
        count(&roam_ok(base()), |e| matches!(e, Event::Roam { .. })),
        2
    );
    assert_eq!(
        count(&sleep_ok(base()), |e| matches!(e, Event::Power { .. })),
        2
    );
}

#[test]
fn the_fake_listener_plays_the_script_and_a_drop_joins_its_thread_within_a_second() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let handle = start(
        roam_ok(base()),
        Box::new(move |s| sink.lock().unwrap().push(s)),
    );
    let deadline = Instant::now() + Duration::from_secs(2);
    while seen.lock().unwrap().len() < 6 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(
        seen.lock().unwrap()[0].event,
        Event::Status(Status::Listening(_))
    ));
    assert_eq!(seen.lock().unwrap().len(), 6);
    let dropped = Instant::now();
    drop(handle);
    assert!(
        dropped.elapsed() < Duration::from_secs(1),
        "{:?}",
        dropped.elapsed()
    );
}
