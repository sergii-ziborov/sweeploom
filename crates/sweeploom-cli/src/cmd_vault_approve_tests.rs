use std::cell::{Cell, RefCell};

use super::*;

/// A desk that records what happened, in order.
struct Fake {
    terminal: bool,
    row: Option<ControlRow>,
    yes: bool,
    typed: &'static str,
    answer: Result<bool>,
    steps: RefCell<Vec<String>>,
    sent: Cell<bool>,
}

impl Fake {
    fn new() -> Self {
        Self {
            terminal: true,
            row: Some(ControlRow {
                id: "ab".to_owned(),
                op: "passkey".to_owned(),
                name: "gpt\u{1b}[2J".to_owned(),
                rp_id: Some("chatgpt.com".to_owned()),
                user_name: Some("ada".to_owned()),
                process: Some("sweeploom.exe (pid 42)".to_owned()),
                age_s: 7,
            }),
            yes: true,
            typed: "test-pass-ok",
            answer: Ok(true),
            steps: RefCell::new(Vec::new()),
            sent: Cell::new(false),
        }
    }

    fn step(&self, text: impl Into<String>) {
        self.steps.borrow_mut().push(text.into());
    }

    fn steps(&self) -> Vec<String> {
        self.steps.borrow().clone()
    }
}

impl Desk for Fake {
    fn terminal(&self) -> bool {
        self.terminal
    }
    fn show(&self, id: &str) -> Result<Option<ControlRow>> {
        self.step(format!("show {id}"));
        Ok(self.row.clone())
    }
    fn say(&self, text: &str) {
        self.step(format!("say {text}"));
    }
    fn confirm(&self, _: &str) -> bool {
        self.step("confirm");
        self.yes
    }
    fn passphrase(&self) -> std::io::Result<Zeroizing<String>> {
        self.step("passphrase");
        Ok(Zeroizing::new(self.typed.to_owned()))
    }
    fn send(&self, id: &str, passphrase: Zeroizing<String>) -> Result<bool> {
        self.step(format!("send {id}:{}", passphrase.as_str()));
        self.sent.set(true);
        match &self.answer {
            Ok(ok) => Ok(*ok),
            Err(error) => Err(Error::Bad(error.to_string())),
        }
    }
}

#[test]
fn approve_without_a_terminal_fails_before_asking_or_sending() {
    let fake = Fake {
        terminal: false,
        ..Fake::new()
    };
    let error = approve_with("ab", &fake).unwrap_err();
    assert!(error.to_string().contains("terminal"));
    assert!(fake.steps().is_empty(), "{:?}", fake.steps());
}

#[test]
fn the_app_row_is_shown_and_confirmed_before_the_passphrase_is_asked() {
    let fake = Fake::new();
    approve_with("ab", &fake).unwrap();
    let steps = fake.steps();
    assert_eq!(steps[0], "show ab");
    assert!(steps[1].starts_with("say "), "{steps:?}");
    assert!(steps[1].contains("create the passkey \"gpt[2J\" for chatgpt.com as ada"));
    assert!(steps[1].contains("sweeploom.exe (pid 42)") && steps[1].contains("7 s"));
    assert!(
        !steps[1].contains('\u{1b}'),
        "no escape reaches the terminal"
    );
    assert_eq!(
        &steps[2..],
        ["confirm", "passphrase", "send ab:test-pass-ok"]
    );
}

#[test]
fn no_row_or_no_yes_asks_no_passphrase() {
    let gone = Fake {
        row: None,
        ..Fake::new()
    };
    let error = approve_with("ab", &gone).unwrap_err();
    assert!(
        error.to_string().contains("no pending approval ab"),
        "{error}"
    );
    assert_eq!(gone.steps(), ["show ab"]);
    let declined = Fake {
        yes: false,
        ..Fake::new()
    };
    assert!(approve_with("ab", &declined).is_err());
    assert!(!declined.steps().contains(&"passphrase".to_owned()));
    assert!(!declined.sent.get());
    for (line, answer) in [
        ("y\n", true),
        ("YES\r\n", true),
        ("\n", false),
        ("n", false),
    ] {
        assert_eq!(yes(line), answer, "{line:?}");
    }
}

#[test]
fn the_apps_answer_counts() {
    let refused = Fake {
        answer: Ok(false),
        ..Fake::new()
    };
    let error = approve_with("ab", &refused).unwrap_err().to_string();
    assert!(
        error.contains("not approved") && error.contains("another vault"),
        "{error}"
    );
    let empty = Fake {
        typed: "",
        ..Fake::new()
    };
    assert!(approve_with("ab", &empty).is_err());
    assert!(!empty.sent.get());
    let missing = Fake {
        answer: Err(Error::Bad(sweeploom_vault::GUI_MISSING.to_owned())),
        ..Fake::new()
    };
    let error = approve_with("ab", &missing).unwrap_err();
    assert!(error.to_string().contains("GUI not found"));
}

#[test]
fn a_listing_line_is_cleaned_and_names_its_source() {
    let row = Fake::new().row.unwrap();
    let text = line(&row);
    assert_eq!(
        text,
        "ab\tpasskey\tgpt[2J\tchatgpt.com\tsweeploom.exe (pid 42)\t7s"
    );
    let bare = line(&ControlRow {
        id: "cd".to_owned(),
        op: "token".to_owned(),
        name: "openai".to_owned(),
        ..ControlRow::default()
    });
    assert_eq!(bare, "cd\ttoken\topenai\t-\tunknown process\t0s");
    assert!(UNVERIFIED.contains("any program can write these"));
}
