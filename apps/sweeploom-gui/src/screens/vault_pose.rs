//! Poses for the Vault shots (I.3): a screen on the fake vault, put into the state a shot needs.
//! Everything is set directly, with no worker thread and no disk, so a shot is the same every run.

use std::time::Instant;

use sweeploom_vault::{ImportRow, RowStatus};
use zeroize::Zeroizing;

use crate::screens::vault::api::PendingRow;
use crate::screens::vault::edit::Form;
use crate::screens::vault::state::{VaultFake, VaultScreen};
use crate::screens::vault::view::Filter;

/// The request of the approval shot: a password reveal asked for by a named process.
pub(super) fn request() -> PendingRow {
    PendingRow {
        id: "req-demo-1".to_owned(),
        op: "password".to_owned(),
        name: "github-work".to_owned(),
        rp_id: None,
        process: Some("claude.exe".to_owned()),
        ..PendingRow::default()
    }
}

/// One CSV row of the import shot.
fn row(line: usize, title: &str, url: &str, user: &str) -> ImportRow {
    ImportRow {
        line,
        title: title.to_owned(),
        url: Some(url.to_owned()),
        username: user.to_owned(),
        password: Zeroizing::new("demo-pass".to_owned()),
        totp: None,
        notes: Zeroizing::default(),
        tags: vec!["imported".to_owned()],
    }
}

/// Six rows: new, duplicate, same login with another password, and one without a password.
fn csv_rows() -> (Vec<ImportRow>, Vec<RowStatus>) {
    let rows = vec![
        row(
            2,
            "Example shop",
            "https://shop.example.com",
            "alex@example.com",
        ),
        row(3, "GitHub", "https://github.com", "demo@example.com"),
        row(4, "Example mail", "https://mail.example.net", "alex"),
        row(5, "Router admin", "http://192.168.1.1", "admin"),
        row(6, "Example forum", "https://forum.example.net", "alex"),
        row(7, "Broken row", "https://example.com", "nobody"),
    ];
    let statuses = vec![
        RowStatus::New,
        RowStatus::Duplicate,
        RowStatus::New,
        RowStatus::PasswordDiffers,
        RowStatus::New,
        RowStatus::Invalid("no password"),
    ];
    (rows, statuses)
}

/// Select GitHub and load what the pane would have asked a worker for: the code seed and the notes.
fn github(screen: &mut VaultScreen) {
    screen.select(Some("github-work".to_owned()));
    if let Ok(seed) = screen.api.secret("github-work", "totp") {
        screen.detail.set_totp(&seed);
    }
    if let Ok(item) = screen.api.item("github-work") {
        screen
            .detail
            .set_notes(Zeroizing::new(item.notes.to_string()), item.created_ms);
    }
    screen.detail.detail_requested = true;
    screen.detail.seed_requested = true;
}

/// Put a screen that is already on the demo vault into the state of `fake`.
pub(super) fn apply(screen: &mut VaultScreen, fake: VaultFake) {
    let now = Instant::now();
    match fake {
        VaultFake::Unlocked | VaultFake::Hello => github(screen),
        VaultFake::Reveal => {
            screen.select(Some("router-admin".to_owned()));
            if let Ok(value) = screen.api.secret("router-admin", "password") {
                let key = ("router-admin", "password");
                screen.reveal.show(key, value, 3_600, now);
            }
        }
        VaultFake::Edit => {
            github(screen);
            if let Some(summary) = screen.selected_summary().cloned() {
                let mut form = Form::of(&summary);
                form.notes_pending = false;
                // The password is in the form, so its input (and the dice that opens the generator) draws.
                if let Ok(value) = screen.api.secret("github-work", "password")
                    && let Some(field) = form.fields.iter_mut().find(|f| f.id == "password")
                {
                    field.value = value;
                    field.loaded = true;
                }
                form.want_gen = Some("password".to_owned());
                screen.edit = Some(form);
            }
        }
        VaultFake::Attention => {
            screen.view.filter = Filter::Attention;
            screen.select(Some("router-admin".to_owned()));
        }
        VaultFake::Toast => {
            github(screen);
            screen.toasts.trashed("openai-api", "OpenAI API", now);
        }
        VaultFake::Import => {
            let (rows, statuses) = csv_rows();
            screen.import.parsed("Chrome", rows, statuses);
        }
        VaultFake::Approval => {
            github(screen);
            screen.approvals.set(vec![request()], now);
            screen.approvals.open_review(now);
        }
        _ => {}
    }
}
