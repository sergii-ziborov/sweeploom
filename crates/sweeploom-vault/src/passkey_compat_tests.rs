//! Golden fixture made once by p256 0.13. Users keep passkeys stored as
//! PKCS#8 DER from that version, so later p256 versions must still read
//! them, derive the same COSE key and accept old signatures.
//!
//! TEST-ONLY KEY: generated for this fixture and never used for any site.

use p256::ecdsa::signature::Verifier;
use p256::ecdsa::{Signature, VerifyingKey};
use p256::pkcs8::DecodePrivateKey;

use super::*;

const GOLDEN_PKCS8_HEX: &str = concat!(
    "308187020100301306072a8648ce3d020106082a8648ce3d030107046d306b02",
    "01010420ed422b55a6f65f51e922740a70b79caa4aeb0d79cee893aa682a0bd0",
    "38916bd9a1440342000432fb97df78ae45cfd46dc618c2fe5570424d1aea8ebc",
    "add696c5ec0a83b25c3d86e2c7a15cfcc471b69594a47709fa69d2c8a282181f",
    "83b5d3ac4337ab314b3b",
);

const GOLDEN_COSE_HEX: &str = concat!(
    "a501020326200121582032fb97df78ae45cfd46dc618c2fe5570424d1aea8ebc",
    "add696c5ec0a83b25c3d22582086e2c7a15cfcc471b69594a47709fa69d2c8a2",
    "82181f83b5d3ac4337ab314b3b",
);

const GOLDEN_MESSAGE: &[u8] = b"sweeploom golden fixture message";

const GOLDEN_SIG_HEX: &str = concat!(
    "304502201b08bbec3f44d04623b9ca19e0c028f339fb5a96160f2eca4bf92e0c",
    "3c1d9c13022100e5db07f6229d026521640df7a989ed0c192aceb49abac4b406",
    "308877e1c5cbf9",
);

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

/// Verifying key rebuilt only from the stored COSE x and y.
fn golden_verifying_key() -> VerifyingKey {
    let cose = unhex(GOLDEN_COSE_HEX);
    assert_eq!(cose.len(), 77);
    let mut sec1 = vec![0x04];
    sec1.extend_from_slice(&cose[10..42]);
    sec1.extend_from_slice(&cose[45..77]);
    VerifyingKey::from_sec1_bytes(&sec1).unwrap()
}

#[test]
fn golden_pkcs8_from_p256_0_13_decodes() {
    assert!(SecretKey::from_pkcs8_der(&unhex(GOLDEN_PKCS8_HEX)).is_ok());
}

#[test]
fn golden_pkcs8_derives_the_same_cose_key() {
    let secret = SecretKey::from_pkcs8_der(&unhex(GOLDEN_PKCS8_HEX)).unwrap();
    assert_eq!(public_cose(&secret).unwrap(), unhex(GOLDEN_COSE_HEX));
}

#[test]
fn golden_pkcs8_reencodes_byte_for_byte() {
    let golden = unhex(GOLDEN_PKCS8_HEX);
    let secret = SecretKey::from_pkcs8_der(&golden).unwrap();
    assert_eq!(secret.to_pkcs8_der().unwrap().as_bytes(), golden.as_slice());
}

#[test]
fn golden_key_new_signature_verifies() {
    let der = sign(&unhex(GOLDEN_PKCS8_HEX), GOLDEN_MESSAGE).unwrap();
    // RFC 6979 nonces are deterministic: p256 0.13 made exactly these bytes.
    assert_eq!(der, unhex(GOLDEN_SIG_HEX));
    let signature = Signature::from_der(&der).unwrap();
    assert!(
        golden_verifying_key()
            .verify(GOLDEN_MESSAGE, &signature)
            .is_ok()
    );
}

#[test]
fn golden_signature_from_p256_0_13_verifies() {
    let signature = Signature::from_der(&unhex(GOLDEN_SIG_HEX)).unwrap();
    assert!(
        golden_verifying_key()
            .verify(GOLDEN_MESSAGE, &signature)
            .is_ok()
    );
}

#[test]
fn golden_signature_rejects_another_message() {
    let signature = Signature::from_der(&unhex(GOLDEN_SIG_HEX)).unwrap();
    assert!(
        golden_verifying_key()
            .verify(b"another message", &signature)
            .is_err()
    );
}
