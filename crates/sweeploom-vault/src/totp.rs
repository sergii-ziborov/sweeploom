//! One-time codes (RFC 6238 over HMAC-SHA1/256/512). Owner: A1.

use std::fmt;
use std::path::Path;

use hmac::{Hmac, Mac};
use zeroize::Zeroizing;

use crate::items::FieldKind;
use crate::store::{self, Dek};
use crate::{Error, Result};

/// Hash used for the code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TotpAlgo {
    /// HMAC-SHA1 (the usual one).
    Sha1,
    /// HMAC-SHA256.
    Sha256,
    /// HMAC-SHA512.
    Sha512,
}

/// A parsed one-time code seed.
pub struct TotpSpec {
    /// The shared secret bytes.
    pub secret: Zeroizing<Vec<u8>>,
    /// Digits: 6 to 8.
    pub digits: u8,
    /// Period in seconds: 15 to 120.
    pub period: u32,
    /// Hash.
    pub algo: TotpAlgo,
}

impl fmt::Debug for TotpSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TotpSpec")
            .field("digits", &self.digits)
            .field("period", &self.period)
            .field("algo", &self.algo)
            .finish_non_exhaustive()
    }
}

fn bad(text: &str) -> Error {
    Error::Bad(text.to_owned())
}

/// Parse an `otpauth://totp/...` URI or a bare Base32 secret.
pub fn parse_totp(text: &str) -> Result<TotpSpec> {
    let text = text.trim();
    let mut spec = TotpSpec {
        secret: Zeroizing::new(Vec::new()),
        digits: 6,
        period: 30,
        algo: TotpAlgo::Sha1,
    };
    let lower = text
        .get(..10)
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if lower.starts_with("otpauth://") {
        let rest = &text[10..];
        if !rest
            .get(..5)
            .is_some_and(|kind| kind.eq_ignore_ascii_case("totp/"))
        {
            return Err(bad("only time-based (totp) codes are supported"));
        }
        let query = rest
            .split_once('?')
            .map(|(_, query)| query)
            .unwrap_or_default();
        let mut secret = None;
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            let value = percent_decode(value);
            match key.to_ascii_lowercase().as_str() {
                "secret" => secret = Some(value),
                "digits" => spec.digits = value.parse().map_err(|_| bad("digits"))?,
                "period" => spec.period = value.parse().map_err(|_| bad("period"))?,
                "algorithm" => spec.algo = algo(&value)?,
                _ => {}
            }
        }
        let secret = Zeroizing::new(secret.ok_or_else(|| bad("the address has no secret"))?);
        spec.secret = base32(&secret)?;
    } else {
        spec.secret = base32(text)?;
    }
    if !(6..=8).contains(&spec.digits) {
        return Err(bad("a one-time code has 6 to 8 digits"));
    }
    if !(15..=120).contains(&spec.period) {
        return Err(bad("a one-time code period is 15 to 120 seconds"));
    }
    Ok(spec)
}

fn algo(text: &str) -> Result<TotpAlgo> {
    match text.to_ascii_uppercase().replace('-', "").as_str() {
        "SHA1" => Ok(TotpAlgo::Sha1),
        "SHA256" => Ok(TotpAlgo::Sha256),
        "SHA512" => Ok(TotpAlgo::Sha512),
        _ => Err(bad("unknown one-time code algorithm")),
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
            }
            (b'+', _) => {
                out.push(b' ');
                at += 1;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// RFC 4648 Base32: case-insensitive; spaces, dashes and `=` are ignored.
fn base32(text: &str) -> Result<Zeroizing<Vec<u8>>> {
    let mut out = Zeroizing::new(Vec::with_capacity(text.len() * 5 / 8));
    let mut buffer: u64 = 0;
    let mut bits = 0;
    for ch in text
        .chars()
        .filter(|ch| !matches!(ch, ' ' | '-' | '=' | '\t'))
    {
        let value = match ch.to_ascii_uppercase() {
            letter @ 'A'..='Z' => letter as u64 - 'A' as u64,
            digit @ '2'..='7' => digit as u64 - '2' as u64 + 26,
            _ => return Err(bad("the secret is not Base32")),
        };
        buffer = (buffer << 5) | value;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    if out.is_empty() {
        return Err(bad("the secret is empty"));
    }
    Ok(out)
}

fn hmac_of<M: Mac + hmac::digest::KeyInit>(key: &[u8], counter: u64) -> Vec<u8> {
    let mut mac = <M as hmac::digest::KeyInit>::new_from_slice(key)
        .unwrap_or_else(|_| unreachable!("HMAC takes any key length"));
    mac.update(&counter.to_be_bytes());
    mac.finalize().into_bytes().to_vec()
}

/// The code for `spec` at `unix_s`.
#[must_use]
pub fn totp_code(spec: &TotpSpec, unix_s: u64) -> String {
    let counter = unix_s / u64::from(spec.period.max(1));
    let hash = Zeroizing::new(match spec.algo {
        TotpAlgo::Sha1 => hmac_of::<Hmac<sha1::Sha1>>(&spec.secret, counter),
        TotpAlgo::Sha256 => hmac_of::<Hmac<sha2::Sha256>>(&spec.secret, counter),
        TotpAlgo::Sha512 => hmac_of::<Hmac<sha2::Sha512>>(&spec.secret, counter),
    });
    let offset = usize::from(hash[hash.len() - 1] & 0x0f);
    let binary = u32::from_be_bytes([
        hash[offset] & 0x7f,
        hash[offset + 1],
        hash[offset + 2],
        hash[offset + 3],
    ]);
    let digits = u32::from(spec.digits.clamp(6, 8));
    let code = binary % 10_u32.pow(digits);
    format!("{code:0width$}", width = digits as usize)
}

/// The code of the item `name` now, and the seconds left in its period.
pub fn totp_now(folder: &Path, dek: &Dek, name: &str, unix_s: u64) -> Result<(String, u32)> {
    let entry = store::live(store::load(folder, dek)?, name)?;
    let seed = entry
        .item
        .fields
        .iter()
        .find(|one| one.kind == FieldKind::Totp && !one.value.trim().is_empty())
        .ok_or_else(|| Error::Bad(format!("item {name} has no one-time code")))?;
    let spec = parse_totp(&seed.value)?;
    let period = u64::from(spec.period);
    let left = u32::try_from(period - unix_s % period).unwrap_or(spec.period);
    Ok((totp_code(&spec, unix_s), left))
}

#[cfg(test)]
#[path = "totp_tests.rs"]
mod tests;
