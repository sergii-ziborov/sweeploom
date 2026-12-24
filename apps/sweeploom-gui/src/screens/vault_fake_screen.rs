//! Putting a VaultScreen on the fake vault, and the tests of the fake.

use std::path::Path;
use std::time::Duration;

use super::FakeApi;
use crate::screens::vault::api::Probe;
use crate::screens::vault::state::{UnreadableKind, VaultFake, VaultScreen};

#[path = "vault_pose.rs"]
mod pose;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}

impl VaultScreen {
    /// A screen on a fake vault that is open, with the demo items loaded.
    pub(crate) fn on_demo() -> Self {
        Self::on_api(std::sync::Arc::new(FakeApi::demo(now_ms())))
    }

    fn on_api(api: std::sync::Arc<FakeApi>) -> Self {
        let mut screen = Self::with_api(api);
        screen.fake = true;
        screen.loaded = true;
        screen.folder = "D:\\Vault".to_owned();
        screen.unlocked = true;
        screen.locks_at = Some(std::time::Instant::now() + Duration::from_secs(28 * 60));
        screen.hello.supported = Some(true);
        screen.hello.probed = true;
        let api = screen.api.clone();
        screen.data.summaries = api.summaries(now_ms(), 365).unwrap_or_default();
        screen.data.ready = true;
        screen
    }

    /// Put the screen into a canned state for a shot. Fake mode reads nothing from disk.
    pub(crate) fn inject_fake(&mut self, fake: VaultFake) {
        let mut screen = match fake {
            VaultFake::Empty => {
                let mut empty = Self::with_api(std::sync::Arc::new(FakeApi::empty()));
                empty.unlocked = true;
                empty.data.ready = true;
                empty
            }
            VaultFake::Approval => {
                let api = std::sync::Arc::new(FakeApi::demo(now_ms()));
                api.add_pending(pose::request());
                Self::on_api(api)
            }
            VaultFake::Unlocked
            | VaultFake::Hello
            | VaultFake::Reveal
            | VaultFake::Edit
            | VaultFake::Attention
            | VaultFake::Toast
            | VaultFake::Import => Self::on_demo(),
            _ => Self::with_api(std::sync::Arc::new(FakeApi::empty())),
        };
        screen.fake = true;
        screen.loaded = true;
        screen.hello.probed = true;
        screen.hello.supported = Some(true);
        let folder = if fake == VaultFake::NoVault {
            ""
        } else {
            "D:\\Vault"
        };
        screen.folder = folder.to_owned();
        match fake {
            VaultFake::Locked | VaultFake::Hello => screen.hello.slot = true,
            VaultFake::FileMissing => {
                screen.probe = Probe::NoFile;
                screen.recover.candidates = screen.api.candidates(Path::new(folder));
            }
            VaultFake::Missing => screen.probe = Probe::Missing,
            VaultFake::Damaged => {
                screen.unreadable = Some(UnreadableKind::Damaged);
                screen.recover.candidates = screen.api.candidates(Path::new(folder));
            }
            other => pose::apply(&mut screen, other),
        }
        screen.locks_at = screen
            .unlocked
            .then(|| std::time::Instant::now() + Duration::from_secs(28 * 60));
        *self = screen;
    }
}
#[cfg(test)]
mod tests {
    use super::super::PASSPHRASE;
    use super::*;
    use crate::screens::vault::api::{FailKind, VaultApi};

    #[test]
    fn the_demo_has_the_eleven_items_with_the_flags_of_i3() {
        let api = FakeApi::demo(1_765_300_000_000);
        let list = api.summaries(0, 365).unwrap();
        assert_eq!(list.len(), 11);
        let by = |name: &str| list.iter().find(|s| s.name == name).unwrap();
        assert!(by("router-admin").health.weak && by("router-admin").health.reused == 1);
        assert!(by("aws-root").health.old && by("github-work").has_totp);
        assert!(by("old-forum").trashed && by("github-work").favorite);
        assert_eq!(
            api.secret("router-admin", "password").unwrap().as_str(),
            "shared-demo-pass-77"
        );
    }

    #[test]
    fn a_locked_fake_refuses_everything_and_opens_with_its_passphrase() {
        let api = FakeApi::empty();
        assert!(api.summaries(0, 0).is_err());
        assert_eq!(
            api.unlock(Path::new("x"), "nope", None).unwrap_err().kind,
            FailKind::Passphrase
        );
        api.unlock(Path::new("x"), PASSPHRASE, None).unwrap();
        assert!(api.summaries(0, 0).unwrap().is_empty());
        api.lock();
        assert!(matches!(api.session(), Ok(None)));
    }
}
