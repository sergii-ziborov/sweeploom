//! The engine's state on disk (`watch.json`) and its test hooks.

#[cfg(test)]
use std::net::SocketAddr;

#[cfg(test)]
use sweeploom_network::NameSource;

#[cfg(test)]
use super::super::files_job::Runner;
#[cfg(test)]
use super::super::memory::Memory;
#[cfg(test)]
use super::super::persist::Reading;
#[cfg(test)]
use super::super::places::Places;
use sweeploom_core::ProcessKey;

use super::super::store::StoredFile;
use super::Watch;

impl Watch {
    pub(super) fn load_file(&mut self, file: &mut StoredFile) {
        self.dropped = super::super::store::book_in(file, &mut self.book);
        for (exe, at) in std::mem::take(&mut file.exe_seen) {
            self.mem.exe_seen.insert(exe, at);
        }
        for (dir, at) in std::mem::take(&mut file.products) {
            self.mem.products.insert(dir, at);
        }
        self.baselines = std::mem::take(&mut file.baselines);
        self.saved_seen = self.mem.exe_seen.len();
    }

    /// True when `key` was running at the last Watch sample.
    pub(in crate::watch) fn is_running(&self, key: ProcessKey) -> bool {
        self.procs.get(key).is_some()
    }

    /// Processes in the last Watch sample, without SweepLoom itself.
    pub(in crate::watch) fn process_count(&self) -> usize {
        self.procs.list.len()
    }

    pub(super) fn to_file(&self) -> StoredFile {
        let mut file = StoredFile {
            version: super::super::store::VERSION,
            exe_seen: self
                .mem
                .exe_seen
                .iter()
                .map(|(k, v)| (k.clone(), *v))
                .collect(),
            products: self
                .mem
                .products
                .iter()
                .map(|(k, v)| (k.clone(), *v))
                .collect(),
            baselines: self.baselines.clone(),
            ..StoredFile::default()
        };
        super::super::store::book_out(&self.book, &mut file);
        file
    }
}

#[cfg(test)]
impl Watch {
    /// A live engine for tests: demo places, inline jobs, no store.
    #[cfg(test)]
    pub(crate) fn for_tests(runner: Runner, reader: fn() -> Reading) -> Self {
        let mut watch = Self::build(Places::demo(), runner, true, reader);
        watch.mem.sigs = super::super::sigs::Sigs::new(super::super::sigs::fake, true);
        watch.names = |_| NameSource::Address;
        watch.self_pid = u32::MAX;
        watch
    }

    /// A live engine for app-level tests: no file listings, no readings.
    #[cfg(test)]
    pub(crate) fn live_for_tests() -> Self {
        Self::for_tests(|_, _, _| {}, Reading::default)
    }

    /// Tests: set where destination names come from.
    #[cfg(test)]
    pub(crate) fn set_names(&mut self, names: fn(&SocketAddr) -> NameSource) {
        self.names = names;
    }

    /// Tests: treat `pid` as SweepLoom itself.
    #[cfg(test)]
    pub(crate) fn set_self_pid(&mut self, pid: u32) {
        self.self_pid = pid;
    }

    /// Tests: the engine's memory.
    #[cfg(test)]
    pub(crate) fn mem_mut(&mut self) -> &mut Memory {
        &mut self.mem
    }
}
