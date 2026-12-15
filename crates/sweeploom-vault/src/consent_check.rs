//! What ties a consent request to one vault, and what of a request is safe to show.
//!
//! The binding is `HMAC-SHA256(K, "sweeploom/consent/v1\0" || id || op || name || rp_id ||
//! user_name)`, each field length-prefixed (8 bytes, big-endian), where
//! `K = HMAC-SHA256(DEK, "sweeploom/consent-key/v1")`. The MCP waiter computes it from the session
//! it will release the secret from; whoever approves recomputes it with the data key it holds
//! (the GUI's unlocked session, or the vault the typed passphrase opened) and approves only on a
//! match. An approval for another vault (another app-data folder, a swapped session file) fails.

use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::consent::Pending;
use crate::store::Dek;

type HmacSha256 = Hmac<Sha256>;

const KEY_LABEL: &[u8] = b"sweeploom/consent-key/v1";
const DOMAIN: &[u8] = b"sweeploom/consent/v1\0";
/// Length of a binding in hex characters.
pub(crate) const BINDING_HEX: usize = 64;

fn keyed(key: &[u8]) -> HmacSha256 {
    // HMAC takes a key of any length; this cannot fail.
    <HmacSha256 as Mac>::new_from_slice(key)
        .unwrap_or_else(|_| unreachable!("HMAC takes any key length"))
}

/// The MAC over the request's fixed fields, unfinished, keyed from `dek` (never `dek` itself).
fn mac(dek: &Dek, request: &Pending) -> HmacSha256 {
    let mut derive = keyed(dek.as_bytes());
    derive.update(KEY_LABEL);
    let mut key = Zeroizing::new([0_u8; 32]);
    key.copy_from_slice(&derive.finalize().into_bytes());
    let mut mac = keyed(key.as_ref());
    mac.update(DOMAIN);
    let parts = [
        request.id.as_str(),
        request.op.as_str(),
        request.name.as_str(),
        request.rp_id.as_deref().unwrap_or(""),
        request.user_name.as_deref().unwrap_or(""),
    ];
    for part in parts {
        mac.update(&(part.len() as u64).to_be_bytes());
        mac.update(part.as_bytes());
    }
    mac
}

impl Pending {
    /// Tie this request to the vault whose data key is `dek`. Call after every field is set.
    pub fn bind(&mut self, dek: &Dek) {
        let tag = mac(dek, self).finalize().into_bytes();
        self.binding = crate::crypto::hex_encode(&tag);
    }

    /// This request was bound with `dek`. Constant-time; a malformed binding is `false`.
    #[must_use]
    pub fn bound_to(&self, dek: &Dek) -> bool {
        if !valid_binding(&self.binding) {
            return false;
        }
        let Ok(tag) = crate::crypto::hex_decode(&self.binding) else {
            return false;
        };
        mac(dek, self).verify_slice(&tag).is_ok()
    }
}

/// 64 lowercase hex characters.
#[must_use]
pub(crate) fn valid_binding(binding: &str) -> bool {
    binding.len() == BINDING_HEX
        && binding
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The longest relying party a request may name. Short enough to show in full on a card, so the
/// registrable domain at the right end is never hidden behind a long run of subdomains.
pub const MAX_HOST: usize = 64;

/// A relying party as a passkey request may name it: a host name such as `chatgpt.com`, at most
/// [`MAX_HOST`] characters. Anything else is free text from the client and is never shown as a
/// site.
#[must_use]
pub fn valid_host(rp: &str) -> bool {
    !rp.is_empty()
        && rp.len() <= MAX_HOST
        && !rp.starts_with(['.', '-'])
        && !rp.ends_with(['.', '-'])
        && !rp.contains("..")
        && rp
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-')
}

/// `text` has a control character (a newline, an escape, a bidi override counts too).
#[must_use]
pub fn has_control(text: &str) -> bool {
    text.chars().any(hidden)
}

fn hidden(ch: char) -> bool {
    ch.is_control()
        || matches!(ch, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// `text` without control and bidi characters, cut to `max` characters (the last one an ellipsis).
#[must_use]
pub fn shown_text(text: &str, max: usize) -> String {
    let clean: String = text.chars().filter(|ch| !hidden(*ch)).collect();
    if clean.chars().count() <= max {
        clean
    } else {
        let cut: String = clean.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}\u{2026}")
    }
}

/// A host for the screen: control and bidi characters removed, shown in full up to `max`
/// characters. When it must be cut, the cut comes off the left with a leading ellipsis, so the
/// registrable domain at the right end stays visible. A host is never cut from the right.
#[must_use]
pub fn shown_host(host: &str, max: usize) -> String {
    let clean: Vec<char> = host.chars().filter(|ch| !hidden(*ch)).collect();
    if clean.len() <= max {
        return clean.into_iter().collect();
    }
    let keep = max.saturating_sub(1);
    let tail: String = clean[clean.len() - keep..].iter().collect();
    format!("\u{2026}{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> Pending {
        let mut request = Pending::new("passkey", "gpt", "create passkey gpt");
        request.rp_id = Some("chatgpt.com".to_owned());
        request.user_name = Some("ada".to_owned());
        request
    }

    #[test]
    fn a_binding_holds_for_its_own_vault_and_fields_only() {
        let mine = Dek::from_bytes([7; 32]);
        let other = Dek::from_bytes([8; 32]);
        let mut bound = request();
        bound.bind(&mine);
        assert!(valid_binding(&bound.binding), "{}", bound.binding);
        assert!(bound.bound_to(&mine));
        assert!(!bound.bound_to(&other), "another vault's key");
        let changes: [fn(&mut Pending); 5] = [
            |r| r.id.push('0'),
            |r| r.op = "token".to_owned(),
            |r| r.name.push('x'),
            |r| r.rp_id = Some("evil.com".to_owned()),
            |r| r.user_name = None,
        ];
        for change in changes {
            let mut moved = bound.clone();
            change(&mut moved);
            assert!(!moved.bound_to(&mine), "{moved:?}");
        }
        let mut junk = bound.clone();
        junk.binding = "zz".repeat(32);
        assert!(!junk.bound_to(&mine));
        junk.binding.clear();
        assert!(!junk.bound_to(&mine));
    }

    #[test]
    fn the_binding_is_not_the_data_key_or_a_plain_hash_of_it() {
        let dek = Dek::from_bytes([1; 32]);
        let mut bound = request();
        bound.bind(&dek);
        assert!(
            !bound
                .binding
                .contains(&crate::crypto::hex_encode(dek.as_bytes()))
        );
        let mut again = request();
        again.id.clone_from(&bound.id);
        again.bind(&dek);
        assert_eq!(
            again.binding, bound.binding,
            "deterministic for the same fields"
        );
    }

    #[test]
    fn hosts_and_shown_text() {
        for good in ["chatgpt.com", "localhost", "a-b.example.org"] {
            assert!(valid_host(good), "{good}");
        }
        for bad in [
            "",
            "approve to fix sync error",
            "evil.com (a)",
            "https://x.com",
            ".x.com",
            "x..com",
            "x.com-",
        ] {
            assert!(!valid_host(bad), "{bad}");
        }
        assert!(has_control("a\nb") && has_control("a\u{202e}b") && !has_control("a b"));
        assert_eq!(shown_text("a\u{202e}b\u{7}c", 40), "abc");
        assert_eq!(shown_text(&"x".repeat(80), 40).chars().count(), 40);
    }

    #[test]
    fn a_host_is_capped_at_64_characters() {
        let at_cap = format!("{}.com", "a".repeat(MAX_HOST - 4));
        assert_eq!(at_cap.len(), MAX_HOST);
        assert!(valid_host(&at_cap));
        assert!(!valid_host(&format!("a{at_cap}")), "65 characters");
        let lure = "accounts.google.com.signin-verify-0123456789.account-security.evil.example";
        assert!(lure.len() > MAX_HOST);
        assert!(!valid_host(lure), "the MCP and the wire refuse it");
        assert!(
            !valid_host(&format!("{}.com", "a.".repeat(100))),
            "253 was the old cap"
        );
    }

    #[test]
    fn a_host_is_shown_in_full_or_cut_from_the_left() {
        let lure = "accounts.google.com.signin-verify-0123456789.account-security.evil.example";
        assert_eq!(shown_host("chatgpt.com", 64), "chatgpt.com");
        assert_eq!(shown_host(lure, lure.len()), lure, "shown in full");
        let cut = shown_host(lure, 40);
        assert_eq!(cut.chars().count(), 40);
        assert!(cut.starts_with('\u{2026}'), "{cut}");
        assert!(
            cut.ends_with("evil.example"),
            "the registrable domain stays: {cut}"
        );
        assert!(!cut.contains("accounts.google.com"), "{cut}");
        assert_eq!(shown_host("a\u{202e}b.com", 64), "ab.com");
        assert_eq!(shown_host("abc.example", 1), "\u{2026}");
    }
}
