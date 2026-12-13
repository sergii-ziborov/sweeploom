//! Drive classification and signatures (A.7, A.8 of the spec), lazily per mount root and off the
//! UI thread: one "sweeploom-watch-drive" thread per batch, at most one in flight, at most 8 roots
//! and 8 signatures per batch. The UI thread only reads the cache.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crossbeam_channel::{Receiver, TryRecvError};
use sweeploom_watchos::drive::{DriveFacts, DriveKind, VolumeId};
use sweeploom_watchos::sign::Signature;

use super::super::places::canon_str;
use super::files::old;

/// A classification is trusted this long.
const TTL: Duration = Duration::from_secs(600);
/// Roots and signatures per batch.
const PER_BATCH: usize = 8;
/// Signature checks per minute.
const SIGS_PER_MIN: usize = 8;

/// Where drive facts come from. The OS one in the app; a fake in tests.
pub(super) trait Probe: Send + Sync {
    /// `sweeploom-devices` first: `Some(removable_media)`, or an error (P0 stub: `Unsupported`).
    fn devices(&self, root: &Path) -> io::Result<bool>;
    /// Own minimal check.
    fn classify(&self, root: &Path) -> io::Result<DriveFacts>;
    /// Code signature of an exe.
    fn signature(&self, exe: &Path) -> Signature;
    /// Drive letters present (Windows); 0 elsewhere.
    fn mask(&self) -> u32;
}

/// The real OS.
pub(super) struct OsProbe;

impl Probe for OsProbe {
    fn devices(&self, root: &Path) -> io::Result<bool> {
        if cfg!(windows) {
            let guid = sweeploom_devices::guid_of(root)?;
            return sweeploom_devices::identify(&guid).map(|ident| ident.removable_media);
        }
        let mounts = sweeploom_devices::poll_mounts()?;
        mounts
            .iter()
            .find(|ident| ident.mounts.iter().any(|m| m == root))
            .map(|ident| ident.removable_media)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not a known mount"))
    }
    fn classify(&self, root: &Path) -> io::Result<DriveFacts> {
        sweeploom_watchos::drive::classify(root)
    }
    fn signature(&self, exe: &Path) -> Signature {
        sweeploom_watchos::sign::check(exe)
    }
    fn mask(&self) -> u32 {
        sweeploom_watchos::drive::present_mask()
    }
}

/// Nothing is known: the inert engine and tests that do not care.
pub(super) struct NoProbe;

impl Probe for NoProbe {
    fn devices(&self, _: &Path) -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn classify(&self, _: &Path) -> io::Result<DriveFacts> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn signature(&self, _: &Path) -> Signature {
        Signature::Unknown
    }
    fn mask(&self) -> u32 {
        0
    }
}

/// What is known about one root.
#[derive(Clone, Debug)]
pub(super) struct Known {
    /// The kind.
    pub kind: DriveKind,
    /// Identity, when the own check gave it.
    pub volume: Option<VolumeId>,
    /// Bus name.
    pub bus: Option<&'static str>,
    at: SystemTime,
}

#[derive(Default)]
struct Reply {
    roots: Vec<(String, Known)>,
    sigs: Vec<(String, Signature)>,
}

/// The cache and the job.
pub(super) struct Drives {
    probe: Arc<dyn Probe>,
    inline: bool,
    rx: Option<Receiver<Reply>>,
    ready: Option<Reply>,
    known: HashMap<String, Known>,
    sigs: HashMap<String, Signature>,
    want_roots: Vec<(String, PathBuf)>,
    /// The real path of every root ever asked for, to ask again when its facts go stale.
    paths: HashMap<String, PathBuf>,
    want_sigs: Vec<(String, PathBuf)>,
    sig_times: Vec<SystemTime>,
    mask: Option<u32>,
    mask_at: Option<SystemTime>,
    /// When a drive letter appeared while SweepLoom ran (Windows).
    pub arrived: HashMap<String, SystemTime>,
}

impl Drives {
    /// A cache over `probe`; `inline` runs batches on the calling thread (tests).
    pub(super) fn new(probe: Arc<dyn Probe>, inline: bool) -> Self {
        Self {
            probe,
            inline,
            rx: None,
            ready: None,
            known: HashMap::new(),
            sigs: HashMap::new(),
            want_roots: Vec::new(),
            paths: HashMap::new(),
            want_sigs: Vec::new(),
            sig_times: Vec::new(),
            mask: None,
            mask_at: None,
            arrived: HashMap::new(),
        }
    }

    /// The facts of a canonical root, when classified.
    pub(super) fn get(&self, canon_root: &str) -> Option<&Known> {
        self.known.get(canon_root)
    }

    /// A known signature.
    pub(super) fn signature(&self, canon_exe: &str) -> Option<Signature> {
        self.sigs.get(canon_exe).copied()
    }

    /// Ask for a root (its real path), once.
    pub(super) fn want_root(&mut self, real_root: &str, windows: bool) {
        let canon = canon_str(real_root, windows);
        if self.known.contains_key(&canon) || self.want_roots.iter().any(|(c, _)| *c == canon) {
            return;
        }
        let mut path = PathBuf::from(real_root);
        if windows && real_root.len() == 2 {
            path = PathBuf::from(format!("{real_root}\\"));
        }
        self.paths.insert(canon.clone(), path);
        self.ask_again(&canon);
    }

    /// Queue a root already asked for once, unless it is queued.
    fn ask_again(&mut self, canon: &str) {
        if let Some(path) = self.paths.get(canon)
            && !self.want_roots.iter().any(|(c, _)| c == canon)
        {
            self.want_roots.push((canon.to_owned(), path.clone()));
        }
    }

    /// Ask for the signature of an exe, once.
    pub(super) fn want_sig(&mut self, canon_exe: &str, real: &Path) {
        if self.sigs.contains_key(canon_exe) || self.want_sigs.iter().any(|(c, _)| c == canon_exe) {
            return;
        }
        self.want_sigs
            .push((canon_exe.to_owned(), real.to_path_buf()));
    }

    /// Canonical roots of removable, external and optical volumes.
    pub(super) fn removable(&self) -> Vec<String> {
        let mut out: Vec<String> = (self.known.iter())
            .filter(|(_, known)| known.kind.is_removable())
            .map(|(root, _)| root.clone())
            .collect();
        out.sort();
        out
    }

    /// Per-frame work: the mask, expiry, finished batches and the next batch. True when the
    /// set of removable roots changed.
    pub(super) fn tick(&mut self, now: SystemTime) -> bool {
        let before = self.removable();
        self.check_mask(now);
        // Stale facts stay until the new answer, so a stick never drops out between the two.
        let stale: Vec<String> = (self.known.iter_mut())
            .filter(|(_, known)| old(now, known.at, TTL))
            .map(|(root, known)| {
                known.at = now;
                root.clone()
            })
            .collect();
        for root in stale {
            self.ask_again(&root);
        }
        if let Some(reply) = self.poll() {
            for (root, known) in reply.roots {
                self.known.insert(root, Known { at: now, ..known });
            }
            self.sigs.extend(reply.sigs);
        }
        if self.rx.is_none() && self.ready.is_none() {
            self.start(now);
        }
        self.removable() != before
    }

    fn check_mask(&mut self, now: SystemTime) {
        if self
            .mask_at
            .is_some_and(|at| !old(now, at, Duration::from_secs(4)))
        {
            return;
        }
        self.mask_at = Some(now);
        let mask = self.probe.mask();
        if let Some(before) = self.mask.replace(mask)
            && before != mask
        {
            // Letters moved: what a root is may have changed, so ask about each one again.
            let roots: Vec<String> = self.known.drain().map(|(root, _)| root).collect();
            for root in roots {
                self.ask_again(&root);
            }
            for bit in 0..26_u8 {
                if mask & (1 << bit) != 0 && before & (1 << bit) == 0 {
                    self.arrived
                        .insert(format!("{}:", char::from(b'a' + bit)), now);
                }
            }
        }
    }

    fn start(&mut self, now: SystemTime) {
        self.sig_times
            .retain(|at| !old(now, *at, Duration::from_secs(60)));
        let roots: Vec<(String, PathBuf)> = self
            .want_roots
            .drain(..self.want_roots.len().min(PER_BATCH))
            .collect();
        let budget = SIGS_PER_MIN
            .saturating_sub(self.sig_times.len())
            .min(PER_BATCH);
        let sigs: Vec<(String, PathBuf)> = self
            .want_sigs
            .drain(..self.want_sigs.len().min(budget))
            .collect();
        if roots.is_empty() && sigs.is_empty() {
            return;
        }
        self.sig_times.extend(sigs.iter().map(|_| now));
        let probe = Arc::clone(&self.probe);
        if self.inline {
            self.ready = Some(run(probe.as_ref(), &roots, &sigs));
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let spawned = std::thread::Builder::new()
            .name("sweeploom-watch-drive".to_owned())
            .spawn(move || {
                let _ = tx.send(run(probe.as_ref(), &roots, &sigs));
            });
        if spawned.is_ok() {
            self.rx = Some(rx);
        }
    }

    fn poll(&mut self) -> Option<Reply> {
        if let Some(reply) = self.ready.take() {
            return Some(reply);
        }
        match self.rx.as_ref()?.try_recv() {
            Ok(reply) => {
                self.rx = None;
                Some(reply)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                None
            }
        }
    }
}

#[path = "drives_run.rs"]
mod batch;
use batch::run;
