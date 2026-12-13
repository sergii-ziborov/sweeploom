use super::Dict;

impl Dict {
    /// Entries held, for tests: processes, flows, shapes, legacy blocks.
    pub(crate) fn counts(&self) -> [usize; 4] {
        [
            self.procs.len(),
            self.flows.len(),
            self.shapes.len(),
            self.legacy.len(),
        ]
    }

    /// The oldest "last used" serial of any entry, for tests.
    pub(crate) fn oldest_use(&self) -> Option<u32> {
        let procs = self
            .procs
            .iter()
            .filter_map(|(id, _)| self.procs.last_used(id));
        let flows = self
            .flows
            .iter()
            .filter_map(|(id, _)| self.flows.last_used(id));
        procs.chain(flows).min()
    }
}
