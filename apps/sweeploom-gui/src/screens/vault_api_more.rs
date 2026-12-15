//! The helpers of the real API: this PC's device id, random bytes for ids and challenges, the
//! pending requests of the control pipe, their answer, and the pin-report reader.

use sweeploom_vault::{Dek, Error, Layout};

use super::{Fail, HelloApi, PendingRow, RealApi, Res};
use crate::screens::vault::api::Binding;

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

pub(super) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

/// The requests the control pipe holds for a person, as structured rows. Never read from files.
/// `session`: the data key of this app's unlocked vault, to mark requests of another vault.
pub(super) fn pending_rows(session: Option<&Dek>) -> Vec<PendingRow> {
    crate::keyd::hub()
        .rows()
        .into_iter()
        .map(|request| row_of(request, session))
        .collect()
}

/// A pipe request as a row: fixed fields only. The site is the request's own `rp_id` field, and
/// only when it is a host name; the free-text `detail` is never read. Without an unlocked vault
/// the request is `Locked`: nothing here can check it yet. With one, a request bound to another
/// vault is `Foreign`.
pub(super) fn row_of(request: crate::keyd::Request, session: Option<&Dek>) -> PendingRow {
    let passkey = request.op == "passkey";
    PendingRow {
        binding: match session {
            None => Binding::Locked,
            Some(dek) if request.bound_to(dek) => Binding::Bound,
            Some(_) => Binding::Foreign,
        },
        rp_id: request
            .rp_id
            .filter(|rp| passkey && sweeploom_vault::valid_host(rp)),
        user_name: request.user_name.filter(|_| passkey),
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

use crate::screens::vault::approvals::FOREIGN;

/// Answer request `id` of the control pipe. Approve needs this app's unlocked vault (`session`) to
/// be the one the request is bound to; a request of another vault is denied. Then Windows Hello
/// confirms; only when there is no Hello on this PC is the click after the review delay the
/// consent. A busy or failing Hello refuses this attempt.
pub(super) fn decide(
    hello: &dyn HelloApi,
    session: Option<&Dek>,
    id: &str,
    approve: bool,
) -> Res<()> {
    use crate::keyd::Settle;
    use sweeploom_oskit::hello::HelloError;

    let gone = || Fail::other("That request is gone.");
    let hub = crate::keyd::hub();
    let request = hub.row(id).ok_or_else(gone)?;
    let now = std::time::Instant::now();
    if !approve {
        return if hub.answer(id, false, now) {
            Ok(())
        } else {
            Err(gone())
        };
    }
    let Some(dek) = session else {
        return Err(Fail::other(
            "Unlock the vault to approve this request. Nothing was approved.",
        ));
    };
    if !request.bound_to(dek) {
        let _ = hub.answer(id, false, now);
        return Err(Fail::other(&format!("{FOREIGN} It was denied.")));
    }
    match hello.verify(&consent_message(&row_of(request, Some(dek)))) {
        Ok(true) | Err(HelloError::Unsupported) => {}
        Ok(false) => {
            return Err(Fail::other(
                "Windows Hello did not confirm. Nothing was approved.",
            ));
        }
        Err(HelloError::Failed(_)) => {
            return Err(Fail::other(
                "Windows Hello could not confirm right now. Nothing was approved; try again.",
            ));
        }
        Err(error) => return Err(Fail::from(error)),
    }
    match hub.settle(id, |row| row.bound_to(dek), std::time::Instant::now()) {
        Settle::Approved => Ok(()),
        Settle::Refused => Err(Fail::other(&format!("{FOREIGN} It was denied."))),
        Settle::Gone => Err(gone()),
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

    fn request(op: &str, name: &str, detail: &str, rp: Option<&str>) -> crate::keyd::Request {
        crate::keyd::Request {
            id: "a1".into(),
            op: op.into(),
            name: name.into(),
            detail: detail.into(),
            rp_id: rp.map(str::to_owned),
            user_name: rp.map(|_| "ada".to_owned()),
            process: Some("sweeploom.exe (pid 9)".into()),
            ..crate::keyd::Request::default()
        }
    }

    #[test]
    fn the_site_comes_from_the_rp_field_never_from_the_name_or_detail() {
        let spoof = "x for evil.com (a)";
        let detail = format!("create passkey {spoof} for chatgpt.com (ada)");
        let row = row_of(
            request("passkey", spoof, &detail, Some("chatgpt.com")),
            None,
        );
        assert_eq!(row.rp_id.as_deref(), Some("chatgpt.com"));
        assert_eq!(
            consent_message(&row),
            "Allow SweepLoom to create the passkey \"x for evil.com (a)\" for chatgpt.com (once)"
        );
        let none = row_of(
            request("passkey", "x", "create passkey x for evil.com (a)", None),
            None,
        );
        assert_eq!(
            none.rp_id, None,
            "no rp field, no site: the detail is not parsed"
        );
        let junk = row_of(
            request("passkey", "x", "", Some("approve to fix sync")),
            None,
        );
        assert_eq!(
            junk.rp_id, None,
            "a site that is not a host name is not shown"
        );
        let token = row_of(request("token", "x", "", Some("chatgpt.com")), None);
        assert_eq!((token.rp_id, token.user_name), (None, None));
    }

    #[test]
    fn the_hello_message_names_the_item_cleaned() {
        let row = row_of(
            request("passkey", "gpt\u{202e}", "", Some("chatgpt.com")),
            None,
        );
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
