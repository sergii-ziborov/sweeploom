//! `sweeploom vault approve <id>`, `deny <id>` and `pending`. All go to the SweepLoom app over its
//! checked control pipe; no file decides anything.
//!
//! Approve needs a person: stdin must be a real terminal. It first prints the app's own record of
//! the request (operation, item, site, requesting process, age), asks `y/N`, and only then asks
//! for the vault passphrase, typed with no echo. `SWEEPLOOM_VAULT_PASSPHRASE` and
//! `SWEEPLOOM_VAULT_SECRET` are ignored here, because an agent controls the environment of what it
//! runs. The app checks the passphrase against the vault, and the request's binding against the
//! vault the passphrase opened, before it approves. Deny needs nothing: it only removes access.

use std::io::{BufRead, IsTerminal, Write};

use sweeploom_vault::{ControlRow, Error, Layout, MAX_HOST, Result, shown_host, shown_text};
use zeroize::Zeroizing;

use crate::control;

/// What approve needs from the outside world. Tests pass their own; none touches a terminal.
pub(super) trait Desk {
    /// Stdin is a real terminal.
    fn terminal(&self) -> bool;
    /// The app's row for `id`.
    fn show(&self, id: &str) -> Result<Option<ControlRow>>;
    /// Print `text` for the person.
    fn say(&self, text: &str);
    /// Ask `question`; `true` only for an explicit yes.
    fn confirm(&self, question: &str) -> bool;
    /// Read the passphrase with no echo.
    fn passphrase(&self) -> std::io::Result<Zeroizing<String>>;
    /// Send the approve to the app; its answer.
    fn send(&self, id: &str, passphrase: Zeroizing<String>) -> Result<bool>;
}

/// The real terminal and the real pipe.
struct Console;

impl Desk for Console {
    fn terminal(&self) -> bool {
        std::io::stdin().is_terminal()
    }
    fn show(&self, id: &str) -> Result<Option<ControlRow>> {
        control::show(id)
    }
    fn say(&self, text: &str) {
        eprintln!("{text}");
    }
    fn confirm(&self, question: &str) -> bool {
        eprint!("{question}");
        let _ = std::io::stderr().flush();
        let mut line = String::new();
        if std::io::stdin().lock().read_line(&mut line).is_err() {
            return false;
        }
        yes(&line)
    }
    fn passphrase(&self) -> std::io::Result<Zeroizing<String>> {
        rpassword::prompt_password("Vault passphrase: ").map(Zeroizing::new)
    }
    fn send(&self, id: &str, passphrase: Zeroizing<String>) -> Result<bool> {
        control::approve(id, passphrase)
    }
}

/// `y` or `yes`, any case. Anything else, an empty line included, is no.
pub(super) fn yes(line: &str) -> bool {
    matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

/// `vault approve <id>`.
pub(super) fn approve(id: Option<&String>) -> Result<()> {
    let id = id.ok_or_else(|| Error::Bad("id required".to_owned()))?;
    approve_with(id, &Console)?;
    println!("approved {id}");
    Ok(())
}

/// `vault deny <id>`.
pub(super) fn deny(id: Option<&String>) -> Result<()> {
    let id = id.ok_or_else(|| Error::Bad("id required".to_owned()))?;
    if !control::deny(id)? {
        return Err(Error::Bad(format!(
            "no pending approval {id} in the SweepLoom app"
        )));
    }
    println!("denied {id}");
    Ok(())
}

/// The label of rows read from the request files when the app cannot be asked.
pub(super) const UNVERIFIED: &str = "unverified (from files; any program can write these)";

/// `vault pending`: the app's rows when it answers, else the request files, labelled.
pub(super) fn pending() -> Result<()> {
    match control::list() {
        Ok(rows) => {
            if !rows.is_empty() {
                eprintln!("From the SweepLoom app:");
            }
            for row in &rows {
                println!("{}", line(row));
            }
        }
        Err(error) => {
            let rows = sweeploom_vault::pending(&Layout::current().pending_dir())?;
            eprintln!("sweeploom vault: {error}");
            if !rows.is_empty() {
                println!("{UNVERIFIED}:");
            }
            for row in &rows {
                let row = ControlRow {
                    id: row.id.clone(),
                    op: row.op.clone(),
                    name: row.name.clone(),
                    rp_id: row.rp_id.clone(),
                    ..ControlRow::default()
                };
                println!("{}\tunverified", line(&row));
            }
        }
    }
    Ok(())
}

/// One row on one line: id, operation, item, site, process, age. Cleaned for the terminal.
pub(super) fn line(row: &ControlRow) -> String {
    let site = row
        .rp_id
        .as_deref()
        .map_or("-".to_owned(), |rp| shown_host(rp, MAX_HOST));
    let process = row
        .process
        .as_deref()
        .map_or("unknown process".to_owned(), |text| shown_text(text, 64));
    format!(
        "{}\t{}\t{}\t{site}\t{process}\t{}s",
        shown_text(&row.id, 64),
        shown_text(&row.op, 16),
        shown_text(&row.name, 64),
        row.age_s
    )
}

/// What the request asks for, in words, from the app's row.
pub(super) fn card(row: &ControlRow) -> String {
    let name = shown_text(&row.name, 64);
    let asks = match row.op.as_str() {
        "passkey" => {
            let mut text = format!("create the passkey \"{name}\"");
            if let Some(rp) = &row.rp_id {
                text.push_str(&format!(" for {}", shown_host(rp, MAX_HOST)));
            }
            if let Some(user) = &row.user_name {
                text.push_str(&format!(" as {}", shown_text(user, 64)));
            }
            text
        }
        "password" => format!("reveal the password \"{name}\""),
        _ => format!("reveal the token \"{name}\""),
    };
    let process = row
        .process
        .as_deref()
        .map_or("an unknown process".to_owned(), |text| shown_text(text, 64));
    format!(
        "The SweepLoom app holds request {}:\n  asks to  {asks}\n  from     {process}\n  waiting  {} s",
        shown_text(&row.id, 64),
        row.age_s
    )
}

/// The approve rules with the outside world passed in, so tests run no terminal and no pipe.
pub(super) fn approve_with(id: &str, desk: &dyn Desk) -> Result<()> {
    if !desk.terminal() {
        return Err(Error::Bad(
            "approve needs a person at a terminal: run it in a console and type the vault \
             passphrase (SWEEPLOOM_VAULT_PASSPHRASE is ignored here), or approve in the \
             SweepLoom app"
                .to_owned(),
        ));
    }
    let row = desk
        .show(id)?
        .ok_or_else(|| Error::Bad(format!("no pending approval {id} in the SweepLoom app")))?;
    desk.say(&card(&row));
    if !desk.confirm("Approve this request? [y/N] ") {
        return Err(Error::Bad(format!("not approved: {id} was not confirmed")));
    }
    let passphrase = desk
        .passphrase()
        .map_err(|_| Error::Bad("could not read the passphrase".to_owned()))?;
    if passphrase.is_empty() {
        return Err(Error::Bad("passphrase required".to_owned()));
    }
    if desk.send(id, passphrase)? {
        Ok(())
    } else {
        Err(Error::Bad(format!(
            "not approved: wrong passphrase, a request from another vault, or no pending \
             approval {id} in the SweepLoom app"
        )))
    }
}

#[cfg(test)]
#[path = "cmd_vault_approve_tests.rs"]
mod tests;
