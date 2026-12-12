//! Tests of the lock card state.

use super::*;

#[test]
fn five_failures_add_a_two_second_wait() {
    let mut card = Card::default();
    let t0 = Instant::now();
    for _ in 0..4 {
        card.refused(t0);
    }
    assert_eq!(card.wait_s(t0), 0);
    card.refused(t0);
    assert_eq!(card.wait_s(t0), 2);
    assert_eq!(card.wait_s(t0 + Duration::from_secs(3)), 0);
    assert!(card.refused && card.shake == 3);
}
