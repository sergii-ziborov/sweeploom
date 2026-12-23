//! Signature checks of program files, cached by canonical path. Checking
//! hashes the whole file, so it runs on its own thread; the rules only read
//! the cache. A check that has not answered yet is `Pending`, and stays so for
//! at most [`PATIENCE`]; after that the file counts as unchecked.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use sweeploom_procio::Signature;
#[cfg(test)]
use sweeploom_storage::path_file_name;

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

/// What is kept per path: the last answer and when it came, and when a check
/// that has not answered yet was sent. A re-check keeps the old answer, so
/// a path that was verified never turns `Pending` again.
struct Entry {
    result: Option<Signature>,
    answered: u64,
    asked: Option<u64>,
}

/// The cache and its worker.
pub(crate) struct Sigs {
    checker: Checker,
    inline: bool,
    known: HashMap<String, Entry>,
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
        let age = |at: u64| now_ms.saturating_sub(at);
        let current = |entry: &Entry| match (entry.asked, &entry.result) {
            (Some(asked), _) if age(asked) < millis(PATIENCE) => true,
            (_, Some(_)) => age(entry.answered) < millis(RECHECK),
            _ => false,
        };
        if self.known.get(canon).is_some_and(current) {
            return;
        }
        if self.known.len() >= CAP {
            self.evict();
        }
        if self.inline {
            let result = (self.checker)(path);
            self.settle(canon, result, now_ms);
            return;
        }
        let sent = self
            .worker()
            .is_some_and(|tx| tx.send((canon.to_owned(), path.to_path_buf())).is_ok());
        if sent {
            let entry = self.known.entry(canon.to_owned()).or_insert(Entry {
                result: None,
                answered: 0,
                asked: None,
            });
            entry.asked = Some(now_ms);
        }
    }

    /// Drop the quarter of the paths whose answers are oldest, so the cache
    /// never forgets everything at once and turns every check `Pending`.
    fn evict(&mut self) {
        let mut ages: Vec<(u64, String)> = (self.known.iter())
            .map(|(canon, entry)| (entry.answered, canon.clone()))
            .collect();
        ages.sort_unstable();
        for (_, canon) in ages.into_iter().take(CAP / 4) {
            self.known.remove(&canon);
        }
    }

    fn settle(&mut self, canon: &str, result: Signature, now_ms: u64) {
        let entry = Entry {
            result: Some(result),
            answered: now_ms,
            asked: None,
        };
        self.known.insert(canon.to_owned(), entry);
    }

    /// Take the answers that arrived.
    pub(crate) fn poll(&mut self, now_ms: u64) {
        let Some(rx) = &self.rx else {
            return;
        };
        let answers: Vec<(String, Signature)> = rx.try_iter().collect();
        for (canon, result) in answers {
            self.settle(&canon, result, now_ms);
        }
    }

    /// What is known about `canon` now.
    pub(crate) fn get(&self, canon: &str, now_ms: u64) -> Sig {
        let Some(entry) = self.known.get(canon) else {
            // Never asked: nothing to wait for.
            return if !cfg!(windows) && !self.inline {
                Sig::Unsupported
            } else {
                Sig::Invalid
            };
        };
        match &entry.result {
            Some(Signature::Valid(name)) => Sig::Valid(name.clone()),
            Some(Signature::Unsupported) => Sig::Unsupported,
            Some(Signature::Invalid) => Sig::Invalid,
            None if entry
                .asked
                .is_some_and(|at| now_ms.saturating_sub(at) < millis(PATIENCE)) =>
            {
                Sig::Pending
            }
            None => Sig::Invalid,
        }
    }

    /// A check that was sent and has not answered (tests).
    #[cfg(test)]
    pub(crate) fn hold(&mut self, canon: &str, now_ms: u64) {
        let entry = Entry {
            result: None,
            answered: 0,
            asked: Some(now_ms),
        };
        self.known.insert(canon.to_owned(), entry);
    }

    /// Deliver an answer (tests).
    #[cfg(test)]
    pub(crate) fn answer(&mut self, canon: &str, result: Signature, now_ms: u64) {
        self.settle(canon, result, now_ms);
    }
}

/// The test checker: valid unless the path says `unsigned`. The signer is the
/// real publisher of the well-known programs, "Other Vendor" when the path says
/// `foreign`, and "Test Publisher" for the rest.
#[cfg(test)]
pub(crate) fn fake(path: &Path) -> Signature {
    let lower = path.to_string_lossy().to_lowercase();
    if lower.contains("unsigned") {
        return Signature::Invalid;
    }
    let file = path_file_name(path).to_lowercase();
    let stem = file.strip_suffix(".exe").unwrap_or(&file);
    let name = match stem {
        _ if lower.contains("foreign") => "Other Vendor, Inc.",
        "claude" => "Anthropic, PBC",
        "codex" => "OpenAI, L.L.C.",
        "node" => "OpenJS Foundation",
        "code" => "Microsoft Corporation",
        _ => "Test Publisher",
    };
    Signature::Valid(name.to_owned())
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
        sigs.hold("z", 0);
        assert_eq!(sigs.get("z", millis(PATIENCE) + 1), Sig::Invalid);
    }

    #[test]
    fn a_recheck_keeps_the_old_answer_and_a_full_cache_keeps_most_of_it() {
        let mut sigs = Sigs::new(fake, false);
        sigs.answer("a", Signature::Valid("Test Publisher".to_owned()), 0);
        let later = millis(RECHECK) + 5;
        sigs.ask("a", Path::new("C:/x/a.exe"), later);
        // The re-check is in flight; the old answer still stands.
        assert!(sigs.get("a", later + 1).ok());
        for _ in 0..200 {
            sigs.poll(later + 20);
            if sigs.known.get("a").is_some_and(|e| e.asked.is_none()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(sigs.get("a", later + 20).ok());
        for n in 0..CAP {
            sigs.answer(&format!("p{n}"), Signature::Invalid, 100 + n as u64);
        }
        sigs.ask("new", Path::new("C:/x/new.exe"), 10_000_000);
        assert!(sigs.known.len() > CAP / 2, "{}", sigs.known.len());
        assert_eq!(sigs.get("new", 10_000_001), Sig::Pending);
        assert_eq!(sigs.get("p3999", 10_000_001), Sig::Invalid);
    }
}
