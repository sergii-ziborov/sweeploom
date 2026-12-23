//! PowerShell `-EncodedCommand` decoding, for reading only. The value is
//! base64 of UTF-16LE text. Nothing here runs anything: the result is shown as
//! text. Bad input (not base64, odd lengths, binary) gives `None`, never a panic.

use super::places::norm_name;

/// Longest value decoded, in base64 characters.
const MAX_IN: usize = 64 * 1024;
/// Longest decoded text kept, in bytes.
pub(crate) const MAX_OUT: usize = 4096;

/// A decoded command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Decoded {
    /// The script text.
    pub text: String,
    /// Only the start of the value was available (cut by redaction or size).
    pub partial: bool,
}

/// `-EncodedCommand`, `-enc`, `-ec`, `-e` and every other prefix of it that
/// PowerShell accepts, with `-` or `/`.
fn is_param(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    let Some(name) = lower.strip_prefix('-').or_else(|| lower.strip_prefix('/')) else {
        return false;
    };
    name == "ec" || (!name.is_empty() && "encodedcommand".starts_with(name))
}

/// The value after the encoded-command parameter, quotes removed.
pub(crate) fn encoded_arg(command: &str) -> Option<&str> {
    let mut tokens = command.split_whitespace();
    while let Some(token) = tokens.next() {
        if is_param(token) {
            return tokens
                .next()
                .map(|value| value.trim_matches(|c| c == '"' || c == '\''));
        }
    }
    None
}

fn sextet(byte: u8) -> Option<u8> {
    match byte {
        b'A'..=b'Z' => Some(byte - b'A'),
        b'a'..=b'z' => Some(byte - b'a' + 26),
        b'0'..=b'9' => Some(byte - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

/// Base64 to bytes. `None` for a character outside the alphabet or a length
/// no encoder makes.
fn base64(value: &str) -> Option<Vec<u8>> {
    let body = value.trim_end_matches('=');
    if body.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for byte in body.bytes() {
        acc = (acc << 6) | u32::from(sextet(byte)?);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

/// Decode base64 UTF-16LE text. A value that runs into a cut (`…`) or past
/// [`MAX_IN`] is decoded up to there and marked partial.
pub(crate) fn utf16le_base64(value: &str) -> Option<Decoded> {
    let end = value
        .bytes()
        .position(|b| sextet(b).is_none() && b != b'=')
        .unwrap_or(value.len());
    let mut partial = end < value.len();
    let mut usable = &value[..end];
    if usable.len() > MAX_IN {
        usable = &usable[..MAX_IN];
        partial = true;
    }
    if partial {
        // A cut value decodes only in whole groups of four.
        usable = &usable[..usable.len() / 4 * 4];
    }
    if usable.len() < 4 {
        return None;
    }
    let bytes = base64(usable)?;
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    partial |= bytes.len() % 2 == 1;
    let text = String::from_utf16_lossy(&units);
    let text = text.trim_start_matches('\u{feff}');
    let odd = text
        .chars()
        .filter(|c| (c.is_control() && !c.is_whitespace()) || *c == '\u{fffd}')
        .count();
    // Scripts are mostly ASCII even with comments in other languages; random
    // bytes that happen to be base64 are not.
    let total = text.chars().count();
    let ascii = text.chars().filter(char::is_ascii).count();
    if text.trim().is_empty() || odd * 10 > total || ascii * 10 < total * 6 {
        return None;
    }
    let mut text = text.to_owned();
    if text.len() > MAX_OUT {
        let mut cut = MAX_OUT;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        partial = true;
    }
    Some(Decoded { text, partial })
}

/// The text kept on a process card: redacted like a command line, with a
/// closing note when only the start could be decoded.
pub(crate) fn shown(decoded: &Decoded) -> String {
    let lines: Vec<String> = decoded.text.lines().map(super::redact::text).collect();
    let mut text = lines.join("\n");
    if decoded.partial {
        text.push_str(PARTIAL);
    }
    text
}

/// Appended to a decoded text that is only the start of the command.
pub(crate) const PARTIAL: &str = "\n\u{2026} (only the start was kept)";

/// The decoded `-EncodedCommand` of a PowerShell command line, if it has one.
/// Other programs' `-e` means something else and is never decoded.
pub(crate) fn powershell(name: &str, command: &str) -> Option<Decoded> {
    let norm = norm_name(name);
    let shell = matches!(norm.as_str(), "powershell" | "pwsh" | "powershell_ise");
    shell
        .then(|| encoded_arg(command))
        .flatten()
        .and_then(utf16le_base64)
}

#[cfg(test)]
#[path = "decode_tests.rs"]
mod tests;
