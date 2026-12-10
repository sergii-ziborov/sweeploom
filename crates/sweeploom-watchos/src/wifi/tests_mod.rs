use super::*;

#[test]
fn addresses_and_names_print_and_security_is_ordered_weakest_first() {
    let mac = Mac([0x02, 0, 0, 0, 0xab, 0x0c]);
    assert_eq!(mac.to_string(), "02:00:00:00:ab:0c");
    assert!(mac.locally_administered());
    assert!(!Mac([0x00, 0x1a, 0, 0, 0, 1]).locally_administered());
    assert_eq!(Ssid(b"HomeNet".to_vec()).to_string(), "HomeNet");
    assert_eq!(Ssid(vec![0x48, 0xff, 0x49]).to_string(), "H\u{fffd}I");
    assert!(
        Security::Open < Security::Wpa2Personal && Security::Wpa2Personal < Security::Wpa3Personal
    );
    assert!(Security::Wpa3Transition > Security::Owe);
}

#[test]
fn reason_codes_have_words_and_unknown_ones_a_fallback() {
    assert_eq!(
        reason_text(7),
        "Class 3 frame from a station that is not associated (also the default of common deauth tools)"
    );
    assert_eq!(reason_text(19), "Security element mismatch");
    assert_eq!(reason_text(999), "Other reason");
    for code in [1, 2, 3, 4, 5, 6, 8, 9, 14, 15, 16, 23, 24, 34] {
        assert_ne!(reason_text(code), "Other reason", "{code}");
    }
}

#[test]
fn the_stub_listener_says_unsupported_and_a_handle_runs_its_stop_once() {
    let started = start(Options::default(), Box::new(|_| {}));
    assert_eq!(
        started.err().map(|e| e.kind()),
        Some(io::ErrorKind::Unsupported)
    );
    let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let seen = count.clone();
    let handle = Handle::new(move || {
        seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    drop(handle);
    assert_eq!(count.load(std::sync::atomic::Ordering::SeqCst), 1);
}
