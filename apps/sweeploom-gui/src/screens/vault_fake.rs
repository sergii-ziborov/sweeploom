//! An in-memory vault for tests and shots (I.2, I.3): obviously fake values on `example.com`, no
//! disk, no session file, no clipboard. `VaultScreen::inject_fake` puts the screen on it.
#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::Mutex;

use sweeploom_vault::{Category, FieldKind, FieldMeta, Health, ItemSummary};

use super::api::{Fail, PendingRow};

const DAY: i64 = 86_400_000;
/// The passphrase of the fake vault.
pub(crate) const PASSPHRASE: &str = "correct horse";

struct FakeItem {
    summary: ItemSummary,
    secrets: HashMap<String, String>,
    notes: String,
    created_ms: i64,
}

#[derive(Default)]
struct Store {
    items: Vec<FakeItem>,
    open: bool,
    trashed_at: HashMap<String, i64>,
    pending: Vec<PendingRow>,
    session_error: Option<Fail>,
    folder_error: Option<Fail>,
}

/// The fake backend.
pub(crate) struct FakeApi {
    inner: Mutex<Store>,
}

fn meta(id: &str, label: &str, kind: FieldKind, len: usize) -> FieldMeta {
    FieldMeta {
        id: id.into(),
        label: label.into(),
        kind,
        len,
    }
}

#[allow(clippy::too_many_arguments)]
fn item(
    (name, title, category): (&str, &str, Category),
    subtitle: &str,
    fields: Vec<(FieldMeta, &str)>,
    tags: &[&str],
    age_days: i64,
    now: i64,
) -> FakeItem {
    let non_secret = fields
        .iter()
        .filter(|(m, _)| {
            !m.kind.is_secret() && !matches!(m.kind, FieldKind::MonthYear | FieldKind::Note)
        })
        .map(|(m, v)| (m.id.clone(), (*v).to_owned()))
        .collect();
    let urls = fields
        .iter()
        .filter(|(m, _)| m.kind == FieldKind::Url)
        .map(|(_, v)| (*v).to_owned())
        .collect();
    FakeItem {
        summary: ItemSummary {
            name: name.into(),
            title: title.into(),
            category,
            subtitle: subtitle.into(),
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            favorite: false,
            modified_ms: now - age_days * DAY,
            trashed: false,
            has_totp: fields.iter().any(|(m, _)| m.kind == FieldKind::Totp),
            urls,
            non_secret,
            fields: fields.iter().map(|(m, _)| m.clone()).collect(),
            targets: Vec::new(),
            sequence: None,
            health: Health::default(),
        },
        secrets: fields
            .iter()
            .map(|(m, v)| (m.id.clone(), (*v).to_owned()))
            .collect(),
        notes: String::new(),
        created_ms: now - (age_days + 40) * DAY,
    }
}

/// A Login of the demo: username, password and website.
fn login(now: i64, ids: (&str, &str), who: (&str, &str), site: &str) -> FakeItem {
    use FieldKind::{Secret, Text, Url};
    let fields = vec![
        (meta("username", "Username", Text, who.0.len()), who.0),
        (meta("password", "Password", Secret, who.1.len()), who.1),
        (meta("url", "Website", Url, site.len()), site),
    ];
    item((ids.0, ids.1, Category::Login), who.0, fields, &[], 3, now)
}

/// The four logins of the demo and the trashed one.
fn demo_logins(now: i64) -> Vec<FakeItem> {
    let totp = meta("totp", "One-time code", FieldKind::Totp, 16);
    let mut github = login(
        now,
        ("github-work", "GitHub (work)"),
        ("demo@example.com", "Tr0ub4dor&3-demo-xK9"),
        "https://github.com",
    );
    github.summary.favorite = true;
    github.summary.tags = vec!["work".into()];
    github.summary.targets = vec!["site:github.com".into()];
    github.summary.fields.push(totp.clone());
    github.summary.has_totp = true;
    github
        .secrets
        .insert("totp".into(), "JBSWY3DPEHPK3PXP".into());
    github.notes = "Work account. SSO is on.".into();
    let mut fortinet = login(
        now,
        ("fortinet-vpn", "Fortinet VPN"),
        ("vpn.example.com", "shared-demo-pass-77"),
        "https://vpn.example.com",
    );
    fortinet.summary.targets = vec!["app:FortiClient.exe".into()];
    fortinet.summary.sequence = Some("{USERNAME}{TAB}{PASSWORD}{ENTER}".into());
    fortinet.summary.health.reused = 1;
    let mut router = login(
        now,
        ("router-admin", "Router admin"),
        ("admin", "admin123"),
        "http://192.168.1.1",
    );
    router
        .secrets
        .insert("password".into(), "shared-demo-pass-77".into());
    router.summary.health = Health {
        weak: true,
        reused: 1,
        old: false,
    };
    let mut aws = login(
        now,
        ("aws-root", "AWS root"),
        ("root@example.com", "Aws-demo-9fQ2-long-and-old"),
        "https://aws.example.com",
    );
    aws.summary.health.old = true;
    aws.summary.modified_ms = now - 500 * DAY;
    aws.summary.fields.push(totp);
    aws.summary.has_totp = true;
    aws.secrets.insert("totp".into(), "JBSWY3DPEHPK3PXP".into());
    let mut old = login(
        now,
        ("old-forum", "Old forum"),
        ("alex", "old-forum-demo-pass"),
        "https://forum.example.net",
    );
    old.summary.trashed = true;
    vec![github, fortinet, router, aws, old]
}

/// The other six categories of the demo.
fn demo_others(now: i64) -> Vec<FakeItem> {
    use FieldKind::{Email, MonthYear, Note, Secret, Text};
    let token = item(
        ("openai-api", "OpenAI API", Category::Token),
        "",
        vec![(
            meta("secret", "Secret", Secret, 24),
            "sk-demo-0000000000000000",
        )],
        &[],
        9,
        now,
    );
    let wifi = item(
        ("home-wifi", "Home Wi-Fi", Category::Password),
        "",
        vec![(meta("password", "Password", Secret, 14), "wifi-demo-pass-1")],
        &[],
        30,
        now,
    );
    let passkey = item(
        ("chatgpt-passkey", "chatgpt.com passkey", Category::Passkey),
        "chatgpt.com",
        vec![(meta("rp", "Site", Text, 11), "chatgpt.com")],
        &[],
        20,
        now,
    );
    let note = item(
        ("recovery-codes", "Recovery codes", Category::Note),
        "",
        vec![(
            meta("note", "Note", Note, 30),
            "1111-2222 3333-4444 5555-6666",
        )],
        &[],
        60,
        now,
    );
    let card = item(
        ("visa-4242", "Visa ending 4242", Category::Card),
        "\u{2022}\u{2022}\u{2022}\u{2022} 4242",
        vec![
            (meta("holder", "Cardholder", Text, 9), "Alex Demo"),
            (meta("number", "Number", Secret, 16), "4242 4242 4242 4242"),
            (meta("expiry", "Expiry", MonthYear, 5), "12/29"),
        ],
        &[],
        100,
        now,
    );
    let person = item(
        ("alex-demo", "Alex Demo", Category::Identity),
        "alex@example.net",
        vec![
            (meta("name", "Name", Text, 9), "Alex Demo"),
            (meta("email", "Email", Email, 16), "alex@example.net"),
        ],
        &[],
        200,
        now,
    );
    vec![token, wifi, passkey, note, card, person]
}

/// The eleven items of I.3.
fn demo(now: i64) -> Vec<FakeItem> {
    let mut all = demo_logins(now);
    all.extend(demo_others(now));
    all
}

#[path = "vault_fake_api.rs"]
mod api_impl;
#[path = "vault_fake_screen.rs"]
mod screen_impl;
