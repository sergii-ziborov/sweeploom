use std::path::PathBuf;

use super::*;
use crate::crypto::KdfParams;
use crate::store::{Dek, bind_prf, create_with, put_token, token, unlock, unlock_prf, vault_file};
use crate::{bind_hello, unlock_hello};

const PASS: &str = "test-pass-ok";
const SIGNATURE: [u8; 256] = [9; 256];
const PRF_OUT: [u8; 32] = [4; 32];

fn scratch() -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let id = N.fetch_add(1, Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("sweeploom-drivecopy-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// A vault with a token, a PRF slot and two Hello slots, and its file bytes.
fn vault_with_hello(root: &std::path::Path) -> (PathBuf, Dek, Vec<u8>) {
    let folder = root.join("vault");
    create_with(&folder, PASS, KdfParams::FAST).unwrap();
    let dek = unlock(&folder, PASS).unwrap();
    put_token(&folder, &dek, "openai", "drive-copy-secret").unwrap();
    bind_prf(&folder, &dek, "example.com", b"cred", &[7; 32], &PRF_OUT).unwrap();
    for (device, key_name, challenge) in [
        ("pcone", "SweepLoom Vault planted-key-one", [5_u8; 32]),
        ("pctwo", "SweepLoom Vault planted-key-two", [6_u8; 32]),
    ] {
        bind_hello(&folder, &dek, device, key_name, &challenge, &SIGNATURE).unwrap();
    }
    let bytes = std::fs::read(vault_file(&folder)).unwrap();
    (folder, dek, bytes)
}

fn json(bytes: &[u8]) -> serde_json::Value {
    serde_json::from_slice(bytes).unwrap()
}

#[test]
fn the_copy_has_no_hello_slot_and_keeps_everything_else() {
    let root = scratch();
    let (_, _, bytes) = vault_with_hello(&root);
    // A header field of a newer SweepLoom must survive.
    let mut value = json(&bytes);
    value["future_field"] = serde_json::json!({"keep": [1, 2, 3]});
    let bytes = serde_json::to_vec_pretty(&value).unwrap();
    assert!(has_hello(&bytes));
    let before = json(&bytes);
    let copy = drive_copy(&bytes).unwrap();
    assert!(!has_hello(&copy));
    let after = json(&copy);
    assert!(
        after.get("hello").is_none(),
        "the array is gone, not just empty"
    );
    for key in [
        "body",
        "body_nonce",
        "salt",
        "dek",
        "dek_nonce",
        "prf",
        "id",
        "revision",
        "future_field",
    ] {
        assert_eq!(before[key], after[key], "{key}");
    }
    let mut left = before.as_object().unwrap().clone();
    left.remove("hello");
    assert_eq!(&left, after.as_object().unwrap());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn no_byte_of_a_hello_slot_is_left() {
    let root = scratch();
    let (_, _, bytes) = vault_with_hello(&root);
    let slots = json(&bytes)["hello"].as_array().unwrap().clone();
    assert_eq!(slots.len(), 2);
    let copy = drive_copy(&bytes).unwrap();
    let text = String::from_utf8(copy).unwrap();
    for slot in &slots {
        for field in ["device", "key_name", "challenge", "dek_nonce", "dek"] {
            let planted = slot[field].as_str().unwrap();
            assert!(!text.contains(planted), "{field} leaked");
        }
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_copy_still_opens_with_the_passphrase_and_the_prf_output() {
    let root = scratch();
    let (_, dek, bytes) = vault_with_hello(&root);
    let copy = drive_copy(&bytes).unwrap();
    let other = root.join("restored");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(vault_file(&other), &copy).unwrap();
    crate::check_structure(&copy).unwrap();
    let by_pass = unlock(&other, PASS).unwrap();
    assert_eq!(by_pass.as_bytes(), dek.as_bytes(), "same data key");
    assert_eq!(
        token(&other, &by_pass, "openai").unwrap(),
        "drive-copy-secret"
    );
    let by_prf = unlock_prf(&other, &PRF_OUT).unwrap();
    assert_eq!(by_prf.as_bytes(), dek.as_bytes());
    crate::verify_opens_bytes(&copy, &dek).unwrap();
    assert!(
        unlock_hello(&other, "pcone", &SIGNATURE).is_err(),
        "the Hello unlock does not travel"
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn stripping_twice_gives_the_same_bytes() {
    let root = scratch();
    let (_, _, bytes) = vault_with_hello(&root);
    let once = drive_copy(&bytes).unwrap();
    assert_ne!(once, bytes);
    assert_eq!(drive_copy(&once).unwrap(), once);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_vault_without_hello_comes_back_unchanged() {
    let root = scratch();
    let folder = root.join("vault");
    create_with(&folder, PASS, KdfParams::FAST).unwrap();
    let bytes = std::fs::read(vault_file(&folder)).unwrap();
    assert!(!has_hello(&bytes));
    assert_eq!(drive_copy(&bytes).unwrap(), bytes);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn unknown_fields_inside_the_slots_survive() {
    let root = scratch();
    let (_, _, bytes) = vault_with_hello(&root);
    let mut value = json(&bytes);
    // A v3 header: a version field and a new field inside the PRF slot.
    value["version"] = 3.into();
    value["prf"]["v"] = 3.into();
    value["prf"]["future"] = serde_json::json!({"salt2": "abc", "list": [1, 2]});
    value["future_slots"] = serde_json::json!([{"kind": "x", "nested": {"deep": true}}]);
    let bytes = serde_json::to_vec_pretty(&value).unwrap();
    let copy = json(&drive_copy(&bytes).unwrap());
    assert_eq!(copy["prf"], value["prf"], "the PRF slot is kept whole");
    assert_eq!(copy["prf"]["v"], 3);
    assert_eq!(copy["future_slots"], value["future_slots"]);
    assert!(copy.get("hello").is_none());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_file_without_hello_is_byte_identical_whatever_its_layout() {
    let root = scratch();
    let (_, _, bytes) = vault_with_hello(&root);
    let mut value = json(&bytes);
    value.as_object_mut().unwrap().remove("hello");
    value["prf"]["v"] = 3.into();
    // Compact, not pretty; no key, an empty array or null: none of them is rewritten.
    for hello in [
        None,
        Some(serde_json::json!([])),
        Some(serde_json::Value::Null),
    ] {
        let mut v = value.clone();
        if let Some(hello) = hello {
            v["hello"] = hello;
        }
        let input = serde_json::to_vec(&v).unwrap();
        assert!(!has_hello(&input));
        assert_eq!(drive_copy(&input).unwrap(), input, "byte for byte");
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_hello_value_of_an_unknown_shape_is_dropped_too() {
    let root = scratch();
    let (_, _, bytes) = vault_with_hello(&root);
    let mut value = json(&bytes);
    value["hello"] = serde_json::json!({"device": "pcone", "dek": PLANTED_SHAPE});
    let input = serde_json::to_vec(&value).unwrap();
    assert!(has_hello(&input));
    let copy = drive_copy(&input).unwrap();
    assert!(
        !String::from_utf8(copy.clone())
            .unwrap()
            .contains(PLANTED_SHAPE)
    );
    assert!(json(&copy).get("hello").is_none());
    let _ = std::fs::remove_dir_all(root);
}

const PLANTED_SHAPE: &str = "planted-hello-of-a-new-shape";

#[test]
fn the_version_is_not_hard_coded() {
    let root = scratch();
    let (_, _, bytes) = vault_with_hello(&root);
    for version in [1, 2, 3, 9] {
        let mut value = json(&bytes);
        value["version"] = version.into();
        let copy = drive_copy(&serde_json::to_vec(&value).unwrap()).unwrap();
        let after = json(&copy);
        assert_eq!(after["version"], version);
        assert!(after.get("hello").is_none());
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn input_that_is_not_a_vault_file_is_refused() {
    for bad in [
        &b""[..],
        b"not json",
        b"[]",
        b"{}",
        b"{\"truncated\":",
        br#"{"version":2,"hello":[]}"#,
        br#"{"version":2,"hello":[{"device":"pc"}]}"#,
        br#"{"salt":"s","dek_nonce":"n","dek":"d","body_nonce":"b","body":7,"hello":[1]}"#,
    ] {
        assert!(
            drive_copy(bad).is_err(),
            "{:?}",
            String::from_utf8_lossy(bad)
        );
        assert!(!has_hello(bad));
    }
}
