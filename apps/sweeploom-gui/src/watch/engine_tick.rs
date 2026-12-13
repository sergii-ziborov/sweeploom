//! Per-frame engine work: file batches, persistence checks and saving.
//! Everything slow runs on its own thread; the UI thread only polls.

use std::time::{Duration, Instant, SystemTime};

use crossbeam_channel::{Receiver, TryRecvError};
use eframe::egui;

use super::super::TickGate;
use super::super::files_job::{META_MAX, MetaAsk, RECHECK_MS, Reply};
use super::super::memory::ms;
use super::super::persist::{self, Reading};
use super::super::places::parent;
use super::super::rules_file::{FileCtx, judge};
use super::Watch;

/// Persistence checks run this often.
const CHECK_EVERY: Duration = Duration::from_secs(300);
/// Exe lookups per meta pass; the rest go to project roots.
const META_EXES: usize = 40;
/// Folders of document writers looked up per pass, before any exe: a rewrite
/// that moves from folder to folder is gone before a late answer arrives.
const DOC_ROOTS: usize = 16;

/// The persistence-check scheduler.
pub(super) struct Checks {
    reader: fn() -> Reading,
    inline: bool,
    rx: Option<Receiver<Reading>>,
    ready: Option<Reading>,
    last: Option<SystemTime>,
}

impl Checks {
    pub(super) fn new(reader: fn() -> Reading, inline: bool) -> Self {
        Self {
            reader,
            inline,
            rx: None,
            ready: None,
            last: None,
        }
    }

    fn start(&mut self, now: SystemTime) {
        let due = self
            .last
            .is_none_or(|last| now.duration_since(last).is_ok_and(|gap| gap >= CHECK_EVERY));
        if !due || self.rx.is_some() || self.ready.is_some() {
            return;
        }
        self.last = Some(now);
        let reader = self.reader;
        if self.inline {
            self.ready = Some(reader());
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let spawned = std::thread::Builder::new()
            .name("sweeploom-watch-checks".to_owned())
            .spawn(move || {
                let _ = tx.send(reader());
            });
        if spawned.is_ok() {
            self.rx = Some(rx);
        }
    }

    fn poll(&mut self) -> Option<Reading> {
        if let Some(reading) = self.ready.take() {
            return Some(reading);
        }
        match self.rx.as_ref()?.try_recv() {
            Ok(reading) => {
                self.rx = None;
                Some(reading)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                None
            }
        }
    }

    fn busy(&self) -> bool {
        self.rx.is_some()
    }
}

impl Watch {
    /// Per-frame work: file batches, persistence checks, saving. Never blocks.
    pub(crate) fn tick(&mut self, ctx: Option<&egui::Context>, now: SystemTime, gate: TickGate) {
        if self.inert || !self.enabled || self.fake {
            return;
        }
        let mut arrived = false;
        if let Some(reply) = self.files.poll() {
            self.apply_files(reply, now);
            arrived = true;
        }
        if let Some(reading) = self.checks.poll() {
            for finding in persist::diff(&mut self.baselines, reading, &self.places) {
                self.fold(finding, now);
            }
            self.book.trim();
            self.dirty = true;
            arrived = true;
        }
        let wifi = self.wifi.poll(now, &self.book.disabled);
        if !wifi.is_empty() {
            self.fold_wifi(wifi, now);
            arrived = true;
        }
        arrived |= self.activity.tick(now, &mut self.places);
        self.checks.start(now);
        let files_ok = gate.visible
            && gate.focused
            && !gate.inspector_open
            && !crate::edition::STORE
            && !sweeploom_procio::background_stopped();
        if files_ok && !self.files.busy() {
            let alerted = self.alerted();
            if let Some(mut job) = self.files.plan(now, &self.procs, &self.mem, &alerted) {
                job.meta = self.meta_ask(now);
                self.files.start(job, &self.places);
            }
        }
        self.save_if_due();
        if let Some(ctx) = ctx {
            if arrived {
                ctx.request_repaint();
            } else if self.files.busy() || self.checks.busy() {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
    }

    fn apply_files(&mut self, reply: Reply, now: SystemTime) {
        self.activity.on_files(&reply.extra, now);
        for (exe, meta) in reply.exes {
            self.mem.meta.insert(exe, meta);
        }
        for (dir, inside) in reply.roots {
            self.mem.roots.insert(dir, inside);
        }
        let ctx = FileCtx {
            now,
            procs: &self.procs,
            places: &self.places,
            mem: &self.mem,
            public: &self.public,
            hot_batch: reply.hot,
        };
        let mut findings = judge(&ctx, &reply.lists, &mut self.docs);
        let held = &mut self.held;
        let now_ms = ms(now);
        super::super::origin::attribute(&mut findings, held, &self.places, &self.mem, now_ms);
        for finding in findings {
            self.fold(finding, now);
        }
        self.book.trim();
    }

    /// Exes to stat and folders to test, at most [`META_MAX`] in all.
    fn meta_ask(&mut self, now: SystemTime) -> MetaAsk {
        let mut ask = MetaAsk::default();
        let docs: Vec<String> = self
            .docs
            .ask_roots
            .keys()
            .take(DOC_ROOTS)
            .cloned()
            .collect();
        for dir in docs {
            if let Some(real) = self.docs.ask_roots.remove(&dir) {
                ask.roots.push((dir, real));
            }
        }
        let doc_roots = ask.roots.len();
        let now_ms = ms(now);
        let sep = self.places.sep();
        for proc in &self.procs.list {
            let (Some(canon), Some(real)) = (&proc.exe_c, &proc.exe) else {
                continue;
            };
            if proc.system || ask.exes.len() >= META_EXES {
                continue;
            }
            let stagger = u64::from(proc.key.pid % 60) * 1000;
            let due = self
                .mem
                .meta
                .peek(canon)
                .is_none_or(|meta| now_ms >= meta.checked_ms + RECHECK_MS + stagger);
            if due && !ask.exes.iter().any(|(known, _)| known == canon) {
                ask.exes.push((canon.clone(), real.clone()));
            }
            let dir = parent(canon, sep);
            let home = super::super::places::under(canon, &self.places.home, sep);
            if home
                && !proc.dev_path
                && self.mem.roots.peek(dir).is_none()
                && ask.roots.len() < doc_roots + 8
                && let Some(real_dir) = real.parent()
            {
                ask.roots.push((dir.to_owned(), real_dir.to_path_buf()));
            }
        }
        debug_assert!(ask.exes.len() + ask.roots.len() <= META_MAX);
        ask
    }

    fn save_if_due(&mut self) {
        let seen = self.mem.exe_seen.len();
        let dirty = self.dirty || self.book.dirty || seen != self.saved_seen;
        let now = Instant::now();
        if !dirty || !self.store.as_ref().is_some_and(|store| store.due(now)) {
            return;
        }
        let file = self.to_file();
        if let Some(store) = &mut self.store {
            store.save_async(file, now);
        }
        self.dirty = false;
        self.book.dirty = false;
        self.saved_seen = seen;
    }
}
