use super::*;

/// What `powershell -EncodedCommand` expects: base64 of UTF-16LE.
pub(crate) fn encode(script: &str) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n =
            chunk.iter().fold(0u32, |acc, b| acc << 8 | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[test]
fn every_spelling_of_the_parameter_is_found() {
    let value = encode("Get-Date");
    for flag in [
        "-EncodedCommand",
        "-enc",
        "-ec",
        "-e",
        "-En",
        "/enc",
        "-encodedc",
    ] {
        let cmd = format!("powershell.exe -NoProfile {flag} {value}");
        assert_eq!(encoded_arg(&cmd), Some(value.as_str()), "{flag}");
        let got = powershell("powershell.exe", &cmd).expect("decodes");
        assert_eq!(got.text, "Get-Date");
        assert!(!got.partial);
    }
    // -ExecutionPolicy and -File are not it; nor is a missing value.
    assert_eq!(
        encoded_arg("powershell -ExecutionPolicy Bypass -File x.ps1"),
        None
    );
    assert_eq!(encoded_arg("powershell -enc"), None);
    let quoted = format!("pwsh -enc \"{value}\"");
    assert_eq!(powershell("pwsh", &quoted).unwrap().text, "Get-Date");
}

#[test]
fn other_programs_and_bad_input_are_never_decoded() {
    let value = encode("Write-Output hi");
    // node -e takes JavaScript, not base64.
    assert_eq!(powershell("node.exe", &format!("node -e {value}")), None);
    for bad in [
        "",
        "A",
        "AB",
        "!!!!",
        "QUJD$",
        "====",
        "QQ=Q",
        "\u{e9}\u{e9}\u{e9}\u{e9}",
        "QUJDRA==",
    ] {
        assert_eq!(utf16le_base64(bad), None, "{bad:?}");
    }
    // Binary that is valid base64 but not UTF-16 text.
    assert_eq!(utf16le_base64("AAAAAAAAAAAAAAAA"), None);
    assert_eq!(utf16le_base64(&"/////".repeat(40)), None);
}

#[test]
fn a_cut_or_odd_value_decodes_its_start_and_says_so() {
    let script = "$claude = 'x'; node C:\\Users\\demo\\.claude\\hooks\\mcp.mjs; Get-ChildItem";
    let value = encode(script);
    let cut = format!("{}\u{2026} ({} chars)", &value[..120], value.len());
    let got = utf16le_base64(&cut).expect("start decodes");
    assert!(got.partial);
    assert!(script.starts_with(&got.text), "{}", got.text);
    // 120 base64 characters are 90 bytes, 45 UTF-16 units.
    assert_eq!(got.text.chars().count(), 45);
    // A byte short of a whole UTF-16 unit.
    let odd = encode("abc");
    let got = utf16le_base64(&odd[..odd.len() - 1]).expect("decodes");
    assert!(got.text.starts_with("ab"));
    // Missing padding is fine.
    let unpadded = encode("Get-Date").trim_end_matches('=').to_owned();
    assert_eq!(utf16le_base64(&unpadded).unwrap().text, "Get-Date");
}

#[test]
fn huge_values_are_capped() {
    let value = encode(&"Write-Host 1; ".repeat(2000));
    let got = utf16le_base64(&value).expect("decodes");
    assert!(got.partial);
    assert!(got.text.len() <= MAX_OUT);
    let giant = encode(&"A".repeat(MAX_IN));
    let got = utf16le_base64(&giant).expect("decodes the first part");
    assert!(got.partial);
}
