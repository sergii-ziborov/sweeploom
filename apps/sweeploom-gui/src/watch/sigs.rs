//! Signature checks of program files, cached by canonical path. Checking
//! hashes the whole file, so it runs on its own thread; the rules only read
//! the cache. A check that has not answered yet is `Pending`, and stays so for
//! at most [`PATIENCE`]; after that the file counts as unchecked.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use sweeploom_procio::Signature;

/// How long a check may stay unanswered before the file counts as unchecked.
const PATIENCE: Duration = Duration::from_secs(120);
/// A result is checked again after this long (updates replace files in place).
const RECHECK: Duration = Duration::from_secs(12 * 3600);
/// Paths kept at most.
const CAP: usize = 4000;

/// What Watch knows about one program's signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Sig {
    /// Asked; no answer yet.
    Pending,
    /// Valid; the signer.
    Valid(String),
    /// Unsigned or not verifying, or never answered.
    Invalid,
    /// This platform does not check signatures.
    Unsupported,
}

impl Sig {
    /// Trust may rest on it: valid, or a platform without checks.
    pub(crate) fn ok(&self) -> bool {
        matches!(self, Self::Valid(_) | Self::Unsupported)
    }
}

/// The checker: [`sweeploom_procio::signature`], or a fake in tests.
pub(crate) type Checker = fn(&Path) -> Signature;

/// The cache and its worker.
pub(crate) struct Sigs {
    checker: Checker,
    inline: bool,
    known: HashMap<String, (Option<Signature>, u64)>,
    tx: Option<Sender<(String, PathBuf)>>,
    rx: Option<Receiver<(String, Signature)>>,
}

impl Default for Sigs {
    fn default() -> Self {
        Self::new(sweeploom_procio::signature, false)
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

impl Sigs {
    /// A cache with this checker; `inline` checks on the caller's thread (tests).
    pub(crate) fn new(checker: Checker, inline: bool) -> Self {
        Self {
            checker,
            inline,
            known: HashMap::new(),
            tx: None,
            rx: None,
        }
    }

    fn worker(&mut self) -> Option<&Sender<(String, PathBuf)>> {
        if self.tx.is_none() {
            let (ask_tx, ask_rx) = crossbeam_channel::unbounded::<(String, PathBuf)>();
            let (done_tx, done_rx) = crossbeam_channel::unbounded();
            let checker = self.checker;
            let spawned = std::thread::Builder::new()
                .name("sweeploom-watch-sign".to_owned())
                .spawn(move || {
                    for (canon, path) in ask_rx {
                        if done_tx.send((canon, checker(&path))).is_err() {
                            break;
                        }
                    }
                });
            if spawned.is_ok() {
                self.tx = Some(ask_tx);
                self.rx = Some(done_rx);
            }
        }
        self.tx.as_ref()
    }

    /// Ask for `canon` (real path `path`) unless a fresh answer or check exists.
    pub(crate) fn ask(&mut self, canon: &str, path: &Path, now_ms: u64) {
        let fresh = |(result, at): &(Option<Signature>, u64)| {
            let age = now_ms.saturating_sub(*at);
            match result {
                Some(_) => age < millis(RECHECK),
                None => age < millis(PATIENCE),
            }
        };
        if self.known.get(canon).is_some_and(fresh) {
            return;
        }
        if self.known.len() >= CAP {
            self.known.clear();
        }
        if self.inline {
            let result = (self.checker)(path);
            self.known.insert(canon.to_owned(), (Some(result), now_ms));
            return;
        }
        let sent = self
            .worker()
            .is_some_and(|tx| tx.send((canon.to_owned(), path.to_path_buf())).is_ok());
        if sent {
            self.known.insert(canon.to_owned(), (None, now_ms));
        }
    }

    /// Take the answers that arrived.
    pub(crate) fn poll(&mut self, now_ms: u64) {
        let Some(rx) = &self.rx else {
            return;
        };
        for (canon, result) in rx.try_iter() {
            self.known.insert(canon, (Some(result), now_ms));
        }
    }

    /// What is known about `canon` now.
    pub(crate) fn get(&self, canon: &str, now_ms: u64) -> Sig {
        match self.known.get(canon) {
            Some((Some(Signature::Valid(name)), _)) => Sig::Valid(name.clone()),
            Some((Some(Signature::Unsupported), _)) => Sig::Unsupported,
            Some((Some(Signature::Invalid), _)) => Sig::Invalid,
            Some((None, at)) if now_ms.saturating_sub(*at) < millis(PATIENCE) => Sig::Pending,
            Some((None, _)) => Sig::Invalid,
            None if !cfg!(windows) && !self.inline => Sig::Unsupported,
            // Never asked: nothing to wait for.
            None => Sig::Invalid,
        }
    }
}

/// The test checker: valid unless the path says `unsigned`.
#[cfg(test)]
pub(crate) fn fake(path: &Path) -> Signature {
    if path.to_string_lossy().to_lowercase().contains("unsigned") {
        Signature::Invalid
    } else {
        Signature::Valid("Test Publisher".to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_checks_answer_at_once_and_are_cached() {
        let mut sigs = Sigs::new(fake, true);
        assert_eq!(sigs.get("a", 0), Sig::Invalid);
        sigs.ask("a", Path::new("C:/x/a.exe"), 0);
        sigs.ask("b", Path::new("C:/unsigned/b.exe"), 0);
        assert_eq!(sigs.get("a", 1), Sig::Valid("Test Publisher".to_owned()));
        assert_eq!(sigs.get("b", 1), Sig::Invalid);
        assert!(sigs.get("a", 1).ok() && !sigs.get("b", 1).ok());
    }

    #[test]
    fn a_worker_answer_arrives_and_a_silent_one_times_out() {
        let mut sigs = Sigs::new(fake, false);
        sigs.ask("a", Path::new("C:/x/a.exe"), 0);
        assert_eq!(sigs.get("a", 10), Sig::Pending);
        for _ in 0..200 {
            sigs.poll(20);
            if sigs.get("a", 20) != Sig::Pending {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(sigs.get("a", 20).ok());
        // An answer that never came counts as unchecked after the patience.
        sigs.known.insert("z".to_owned(), (None, 0));
        assert_eq!(sigs.get("z", millis(PATIENCE) + 1), Sig::Invalid);
    }
}
