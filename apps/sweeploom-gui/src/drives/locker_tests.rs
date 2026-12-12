//! Tests of the locker gates. Nothing here can lock: the real locker is not compiled in tests.

use super::locker::{Gates, Locker, NoticeLocker, runtime_locker};

const OPEN: Gates = Gates {
    shots: false,
    shots_fake: false,
    no_lock: false,
};

#[test]
fn every_gate_alone_closes_the_lock() {
    assert!(OPEN.open());
    assert!(
        !Gates {
            shots: true,
            ..OPEN
        }
        .open()
    );
    assert!(
        !Gates {
            shots_fake: true,
            ..OPEN
        }
        .open()
    );
    assert!(
        !Gates {
            no_lock: true,
            ..OPEN
        }
        .open()
    );
}

#[test]
fn the_notice_locker_counts_and_never_claims_to_be_real() {
    let locker = NoticeLocker::default();
    assert!(locker.lock().is_ok() && locker.lock().is_ok());
    assert_eq!(locker.calls(), 2);
    assert!(!locker.real());
}

#[test]
fn a_test_build_always_gets_the_notice_locker() {
    let locker = runtime_locker();
    assert!(!locker.real());
    assert!(locker.lock().is_ok(), "the test locker only records");
}

#[test]
fn the_agent_environment_closes_the_gates() {
    // Every gate and agent run sets SWEEPLOOM_NO_LOCK=1 (the hard rule); the gates must see it.
    if std::env::var_os("SWEEPLOOM_NO_LOCK").is_some() {
        assert!(!Gates::from_env().open());
    }
}
