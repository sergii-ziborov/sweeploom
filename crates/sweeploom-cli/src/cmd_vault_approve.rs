//! `sweeploom vault approve <id>` and `deny <id>`. Both go to the SweepLoom app over its control
//! pipe; no file decides anything.
//!
//! Approve needs a person: stdin must be a real terminal and the vault passphrase is typed with no
//! echo. `SWEEPLOOM_VAULT_PASSPHRASE` and `SWEEPLOOM_VAULT_SECRET` are ignored here, because an
//! agent controls the environment of what it runs. The app checks the passphrase against the
//! vault before it approves. Deny needs nothing: it only removes access.

use std::io::IsTerminal;

use sweeploom_vault::{Error, Result};
use zeroize::Zeroizing;

use crate::control;

/// `vault approve <id>`.
pub(super) fn approve(id: Option<&String>) -> Result<()> {
    let id = id.ok_or_else(|| Error::Bad("id required".to_owned()))?;
    approve_with(
        id,
        std::io::stdin().is_terminal(),
        || rpassword::prompt_password("Vault passphrase: ").map(Zeroizing::new),
        control::approve,
    )?;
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

/// The approve rules with the terminal, the prompt and the pipe passed in, so tests run none.
pub(super) fn approve_with(
    id: &str,
    terminal: bool,
    ask: impl FnOnce() -> std::io::Result<Zeroizing<String>>,
    send: impl FnOnce(&str, Zeroizing<String>) -> Result<bool>,
) -> Result<()> {
    if !terminal {
        return Err(Error::Bad(
            "approve needs a person at a terminal: run it in a console and type the vault \
             passphrase (SWEEPLOOM_VAULT_PASSPHRASE is ignored here), or approve in the \
             SweepLoom app"
                .to_owned(),
        ));
    }
    eprintln!("Approving {id}. The SweepLoom app shows what it asks for.");
    let passphrase = ask().map_err(|_| Error::Bad("could not read the passphrase".to_owned()))?;
    if passphrase.is_empty() {
        return Err(Error::Bad("passphrase required".to_owned()));
    }
    if send(id, passphrase)? {
        Ok(())
    } else {
        Err(Error::Bad(format!(
            "not approved: wrong passphrase, or no pending approval {id} in the SweepLoom app"
        )))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    #[test]
    fn approve_without_a_terminal_fails_before_asking_or_sending() {
        let asked = Cell::new(false);
        let sent = Cell::new(false);
        let result = approve_with(
            "ab",
            false,
            || {
                asked.set(true);
                Ok(Zeroizing::new("p".to_owned()))
            },
            |_, _| {
                sent.set(true);
                Ok(true)
            },
        );
        assert!(result.unwrap_err().to_string().contains("terminal"));
        assert!(!asked.get() && !sent.get());
    }

    #[test]
    fn a_typed_passphrase_goes_to_the_app_and_its_answer_counts() {
        let typed = || Ok(Zeroizing::new("test-pass-ok".to_owned()));
        let seen = Cell::new(String::new());
        approve_with("ab", true, typed, |id, pass| {
            seen.set(format!("{id}:{}", pass.as_str()));
            Ok(true)
        })
        .unwrap();
        assert_eq!(seen.take(), "ab:test-pass-ok");
        let refused = approve_with("ab", true, typed, |_, _| Ok(false)).unwrap_err();
        assert!(refused.to_string().contains("not approved"));
        let empty = approve_with(
            "ab",
            true,
            || Ok(Zeroizing::new(String::new())),
            |_, _| unreachable!(),
        );
        assert!(empty.is_err());
        let missing = approve_with("ab", true, typed, |_, _| {
            Err(Error::Bad(sweeploom_vault::GUI_MISSING.to_owned()))
        });
        assert!(missing.unwrap_err().to_string().contains("GUI not found"));
    }
}
