//! RFC 6238 appendix B vectors and the seed parser.

use super::*;

fn seed(algo: TotpAlgo) -> TotpSpec {
    let ascii: &[u8] = match algo {
        TotpAlgo::Sha1 => b"12345678901234567890",
        TotpAlgo::Sha256 => b"12345678901234567890123456789012",
        TotpAlgo::Sha512 => b"1234567890123456789012345678901234567890123456789012345678901234",
    };
    TotpSpec {
        secret: Zeroizing::new(ascii.to_vec()),
        digits: 8,
        period: 30,
        algo,
    }
}

#[test]
fn rfc_6238_appendix_b() {
    let rows: [(u64, &str, &str, &str); 6] = [
        (59, "94287082", "46119246", "90693936"),
        (1_111_111_109, "07081804", "68084774", "25091201"),
        (1_111_111_111, "14050471", "67062674", "99943326"),
        (1_234_567_890, "89005924", "91819424", "93441116"),
        (2_000_000_000, "69279037", "90698825", "38618901"),
        (20_000_000_000, "65353130", "77737706", "47863826"),
    ];
    for (time, sha1, sha256, sha512) in rows {
        assert_eq!(
            totp_code(&seed(TotpAlgo::Sha1), time),
            sha1,
            "SHA1 at {time}"
        );
        assert_eq!(
            totp_code(&seed(TotpAlgo::Sha256), time),
            sha256,
            "SHA256 at {time}"
        );
        assert_eq!(
            totp_code(&seed(TotpAlgo::Sha512), time),
            sha512,
            "SHA512 at {time}"
        );
    }
}

#[test]
fn a_full_otpauth_address_parses() {
    let spec = parse_totp(
        "otpauth://totp/Example:demo%40example.com?secret=JBSWY3DPEHPK3PXP&issuer=Example&digits=8&period=60&algorithm=SHA256",
    )
    .unwrap();
    assert_eq!(spec.secret.as_slice(), b"Hello!\xde\xad\xbe\xef");
    assert_eq!(
        (spec.digits, spec.period, spec.algo),
        (8, 60, TotpAlgo::Sha256)
    );
    let plain = parse_totp("otpauth://totp/x?secret=JBSWY3DPEHPK3PXP").unwrap();
    assert_eq!(
        (plain.digits, plain.period, plain.algo),
        (6, 30, TotpAlgo::Sha1)
    );
    assert_eq!(totp_code(&plain, 0).len(), 6);
}

#[test]
fn a_bare_secret_with_spaces_and_lower_case_parses() {
    let spec = parse_totp(" jbsw y3dp ehpk 3pxp ").unwrap();
    assert_eq!(spec.secret.as_slice(), b"Hello!\xde\xad\xbe\xef");
    let padded = parse_totp("GEZDGNBVGY3TQOJQ====").unwrap();
    assert_eq!(padded.secret.as_slice(), b"1234567890");
}

#[test]
fn bad_seeds_are_refused() {
    assert!(parse_totp("not base32 !!").is_err());
    assert!(parse_totp("JBSWY3DP1").is_err(), "1 is not a Base32 digit");
    assert!(parse_totp("").is_err());
    assert!(parse_totp("otpauth://hotp/x?secret=JBSWY3DPEHPK3PXP&counter=1").is_err());
    assert!(parse_totp("otpauth://totp/x?issuer=nobody").is_err());
    assert!(parse_totp("otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&digits=9").is_err());
    assert!(parse_totp("otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&period=5").is_err());
    assert!(parse_totp("otpauth://totp/x?secret=JBSWY3DPEHPK3PXP&algorithm=MD5").is_err());
}

#[test]
fn debug_output_hides_the_seed() {
    let spec = parse_totp("JBSWY3DPEHPK3PXP").unwrap();
    let text = format!("{spec:?}");
    assert!(!text.contains("72") && !text.contains("Hello"), "{text}");
    assert!(text.contains("Sha1"));
}
