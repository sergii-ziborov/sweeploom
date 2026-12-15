//! The helpers of the real API: Windows Hello through oskit, this PC's device id, random bytes for
//! ids and challenges, the pending requests of the control pipe and the pin-report reader.

use sweeploom_vault::{Dek, Error, Layout};

use super::{Fail, HelloApi, PendingRow, RealApi, Res};

/// Windows Hello through oskit.
pub(super) struct OskitHello;

impl HelloApi for OskitHello {
    fn supported(&self) -> bool {
        sweeploom_oskit::hello::supported()
    }

    fn create(&self, key: &str) -> Result<(), sweeploom_oskit::hello::HelloError> {
        sweeploom_oskit::hello::create(key)
    }

    fn sign(
        &self,
        key: &str,
        challenge: &[u8; 32],
    ) -> Result<Vec<u8>, sweeploom_oskit::hello::HelloError> {
        sweeploom_oskit::hello::sign(key, challenge)
    }

    fn delete(&self, key: &str) -> Result<(), sweeploom_oskit::hello::HelloError> {
        sweeploom_oskit::hello::delete(key)
    }

    fn verify(&self, message: &str) -> Result<bool, sweeploom_oskit::hello::HelloError> {
        sweeploom_oskit::hello::verify(message, None)
    }
}

impl RealApi {
    /// 16 hex characters that name this PC. Lives in `%LOCALAPPDATA%`, never roams.
    pub(super) fn device(&self) -> Res<String> {
        let path = Layout::current().local_dir().join("vault-device.json");
        if let Ok(text) = std::fs::read_to_string(&path)
            && let Some(id) = text.split('"').nth(3)
            && id.len() == 16
            && id.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Ok(id.to_owned());
        }
        let id: String = random(8).iter().map(|byte| format!("{byte:02x}")).collect();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&path, format!("{{\"device\":\"{id}\"}}\n")).map_err(Error::from)?;
        Ok(id)
    }
}

/// Random bytes from the process hasher keys. Enough for a device id and a Hello challenge, which
/// are not secrets (the Hello signature is).
pub(super) fn random(len: usize) -> Vec<u8> {
    use std::hash::BuildHasher;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_nanos() as u64);
    let mut out = Vec::with_capacity(len + 8);
    let mut round = 0_u64;
    while out.len() < len {
        let word = std::hash::RandomState::new().hash_one(nanos ^ round);
        out.extend_from_slice(&word.to_le_bytes());
        round += 1;
    }
    out.truncate(len);
    out
}

/// Relying party of a passkey request, from the structured part of the record.
pub(super) fn rp_of(op: &str, detail: &str) -> Option<String> {
    if op != "passkey" {
        return None;
    }
    let after = detail.split(" for ").nth(1)?;
    let rp = after.split(" (").next()?.trim();
    // A relying party is a host name. Anything else is free text from the agent: never shown.
    let host = !rp.is_empty()
        && rp.len() <= 253
        && rp
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'.' || byte == b'-');
    host.then(|| rp.to_owned())
}

pub(super) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// The requests the control pipe holds for a person, as structured rows. Never read from files.
pub(super) fn pending_rows() -> Vec<PendingRow> {
    crate::keyd::hub().rows().into_iter().map(row_of).collect()
}

/// A pipe request as a row: fixed fields, the relying party only when it is a host name.
pub(super) fn row_of(request: crate::keyd::Request) -> PendingRow {
    PendingRow {
        rp_id: rp_of(&request.op, &request.detail),
        op: request.op,
        id: request.id,
        name: request.name,
        process: request.process,
    }
}

/// What the Windows Hello prompt says, from the cleaned fixed fields.
pub(super) fn consent_message(row: &PendingRow) -> String {
    let shown = crate::screens::vault::approvals::describe(row);
    match row.op.as_str() {
        "passkey" => match &shown.site {
            Some(site) => format!(
                "Allow SweepLoom to create the passkey \"{}\" for {site} (once)",
                shown.name
            ),
            None => format!(
                "Allow SweepLoom to create the passkey \"{}\" (once)",
                shown.name
            ),
        },
        "password" => format!(
            "Allow SweepLoom to release the password \"{}\" to an app (once)",
            shown.name
        ),
        _ => format!(
            "Allow SweepLoom to release the token \"{}\" to an app (once)",
            shown.name
        ),
    }
}
/// Answer request `id` of the control pipe. Approve asks Windows Hello first where it can prompt;
/// otherwise the click after the review delay is the consent.
pub(super) fn decide(hello: &dyn HelloApi, id: &str, approve: bool) -> Res<()> {
    use sweeploom_oskit::hello::HelloError;

    let gone = || Fail::other("That request is gone.");
    let hub = crate::keyd::hub();
    let row = hub.row(id).map(row_of).ok_or_else(gone)?;
    if approve {
        match hello.verify(&consent_message(&row)) {
            Ok(true) | Err(HelloError::Unsupported) => {}
            Ok(false) => {
                return Err(Fail::other(
                    "Windows Hello did not confirm. Nothing was approved.",
                ));
            }
            Err(error) => return Err(Fail::from(error)),
        }
    }
    if hub.answer(id, approve, std::time::Instant::now()) {
        Ok(())
    } else {
        Err(gone())
    }
}
/// The report of one pin sync, one line per pin.
pub(super) fn sync_report(folder: &std::path::Path, dek: &Dek) -> Res<String> {
    let batch = sweeploom_vault::sync_pins(folder, dek, None)?;
    let mut lines: Vec<String> = batch
        .reports
        .iter()
        .map(sweeploom_vault::format_report)
        .collect();
    if batch.diverged {
        lines.push("sync diverged; nothing was overwritten".to_owned());
    }
    Ok(if lines.is_empty() {
        "Nothing to sync.".to_owned()
    } else {
        lines.join("\n")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_relying_party_comes_from_a_passkey_request_only() {
        assert_eq!(
            rp_of("passkey", "create passkey x for example.com (alex)").as_deref(),
            Some("example.com")
        );
        assert_eq!(rp_of("token", "reveal token x"), None);
        assert_eq!(rp_of("passkey", "nothing here"), None);
        assert_eq!(
            rp_of(
                "passkey",
                "create passkey x for approve to fix sync error (a)"
            ),
            None,
            "free text is not a host name"
        );
    }

    #[test]
    fn the_hello_message_names_the_item_cleaned() {
        let row = row_of(crate::keyd::Request {
            id: "a1".into(),
            op: "passkey".into(),
            name: "gpt\u{202e}".into(),
            detail: "create passkey gpt for chatgpt.com (ada)".into(),
            process: Some("sweeploom.exe (pid 9)".into()),
        });
        assert_eq!(row.process.as_deref(), Some("sweeploom.exe (pid 9)"));
        assert_eq!(
            consent_message(&row),
            "Allow SweepLoom to create the passkey \"gpt\" for chatgpt.com (once)"
        );
        let token = PendingRow {
            op: "token".into(),
            rp_id: None,
            ..row
        };
        assert_eq!(
            consent_message(&token),
            "Allow SweepLoom to release the token \"gpt\" to an app (once)"
        );
    }

    #[test]
    fn random_bytes_have_the_length_asked_and_differ() {
        assert_eq!(random(32).len(), 32);
        assert_ne!(random(16), random(16));
    }
}
