//! Format rules a request must meet before the helper does anything with it, its age
//! limit, request ids and exit code texts. Part of `protocol`. Owner: D2.

use super::{VERSION, exit};
use crate::DiskError;
use crate::model_ops::OpKind;
use crate::model_plan::OpRequest;
use crate::plan::{UNITS, label_problem};

/// A request older than this is refused.
pub const MAX_AGE_MS: u64 = 120_000;
/// A request from further in the future than this is refused.
pub const MAX_SKEW_MS: u64 = 5_000;

fn refuse(text: impl Into<String>) -> DiskError {
    DiskError::Parse(text.into())
}

/// The pipe the helper creates for request `id`.
#[must_use]
pub fn pipe_name(id: &str) -> String {
    format!("sweeploom-diskop-{id}")
}

fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_sid(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("S-1-") else {
        return false;
    };
    let parts: Vec<&str> = rest.split('-').collect();
    text.len() <= 184
        && parts.len() >= 2
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 10 && p.bytes().all(|b| b.is_ascii_digit()))
}

/// `\\?\Volume{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}\`.
#[must_use]
pub fn is_volume_path(text: &str) -> bool {
    let Some(inner) = text
        .strip_prefix("\\\\?\\Volume{")
        .and_then(|rest| rest.strip_suffix("}\\"))
    else {
        return false;
    };
    inner.len() == 36 && inner.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn letter_ok(letter: Option<char>) -> bool {
    letter.is_none_or(|l| l.is_ascii_uppercase())
}

fn op_ok(op: &OpKind) -> Result<(), DiskError> {
    let label = |text: &str| match label_problem(32, text) {
        Some(problem) => Err(refuse(problem)),
        None => Ok(()),
    };
    match op {
        OpKind::Format { label: l, unit, .. } => {
            label(l)?;
            if unit.is_some_and(|u| !UNITS.contains(&u)) {
                return Err(refuse("bad allocation unit"));
            }
            Ok(())
        }
        OpKind::NewVolume {
            label: l, letter, ..
        } => {
            label(l)?;
            letter_ok(*letter)
                .then_some(())
                .ok_or_else(|| refuse("letters are A to Z"))
        }
        OpKind::SetLabel { label: l } => label(l),
        OpKind::SetLetter { letter } => letter_ok(*letter)
            .then_some(())
            .ok_or_else(|| refuse("letters are A to Z")),
        OpKind::Clone { destination } => destination
            .is_some()
            .then_some(())
            .ok_or_else(|| refuse("a clone destination is required")),
        _ => Ok(()),
    }
}

/// Every format rule: version, id, pipe, SID, PID, fingerprint, token, volume path and
/// the operation's own values. Nothing here depends on the clock or the disks.
pub fn validate(request: &OpRequest) -> Result<(), DiskError> {
    if request.v != VERSION {
        return Err(refuse(format!("protocol version {} is not 1", request.v)));
    }
    if !is_hex(&request.id, 32) {
        return Err(refuse("bad request id"));
    }
    if request.pipe != pipe_name(&request.id) {
        return Err(refuse("bad pipe name"));
    }
    if !is_sid(&request.client_sid) {
        return Err(refuse("bad client SID"));
    }
    if request.client_pid == 0 {
        return Err(refuse("bad client process id"));
    }
    if !is_hex(&request.fingerprint, 16) {
        return Err(refuse("bad fingerprint"));
    }
    if request.token.len() > 64 || request.token.chars().any(char::is_control) {
        return Err(refuse("bad token"));
    }
    if let Some(volume) = &request.target.volume
        && !is_volume_path(&volume.0)
    {
        return Err(refuse("bad volume path"));
    }
    op_ok(&request.op)
}

/// The request was issued at most two minutes ago and not in the future.
pub fn check_time(request: &OpRequest, now_ms: u64) -> Result<(), DiskError> {
    if request.issued_ms > now_ms + MAX_SKEW_MS {
        return Err(refuse("the request comes from the future"));
    }
    if now_ms.saturating_sub(request.issued_ms) > MAX_AGE_MS {
        return Err(refuse("the request is too old"));
    }
    Ok(())
}

/// What a helper exit code means, for a `Lost` event.
#[must_use]
pub fn exit_text(code: i32) -> String {
    match code {
        exit::OK => "The helper ended without reporting a result.".to_owned(),
        exit::MALFORMED => "The helper refused a malformed request.".to_owned(),
        exit::BLOCKED => "The helper refused the operation; nothing was done.".to_owned(),
        exit::CHANGED => "The disk layout changed; nothing was done.".to_owned(),
        exit::FAILED => "The operation failed.".to_owned(),
        exit::PIPE => "The helper could not talk to SweepLoom; nothing was done.".to_owned(),
        other => format!("The helper stopped unexpectedly (code {other})."),
    }
}

/// 32 random hex characters: 128 bits from the system generator.
#[must_use]
pub fn new_id() -> String {
    random_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(windows)]
fn random_bytes() -> [u8; 16] {
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };
    let mut bytes = [0_u8; 16];
    // SAFETY: the buffer is valid for 16 bytes; a null algorithm handle with the
    // system-preferred flag is the documented way to use the default generator.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            16,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status != 0 {
        return fallback_bytes();
    }
    bytes
}

#[cfg(not(windows))]
fn random_bytes() -> [u8; 16] {
    let mut bytes = [0_u8; 16];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom")
        && std::io::Read::read_exact(&mut file, &mut bytes).is_ok()
    {
        return bytes;
    }
    fallback_bytes()
}

/// Hash-seeded bytes when the system generator fails. Ids are correlation keys and pipe
/// names; the pipe is protected by its first-instance flag and the client checks.
fn fallback_bytes() -> [u8; 16] {
    use std::hash::{BuildHasher, Hasher};
    let state = std::collections::hash_map::RandomState::new();
    let mut out = [0_u8; 16];
    for (index, chunk) in out.chunks_mut(8).enumerate() {
        let mut hasher = state.build_hasher();
        hasher.write_usize(index);
        hasher.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        chunk.copy_from_slice(&hasher.finish().to_le_bytes());
    }
    out
}
