//! The Explorer chips: which one is on, the one read a tool chip gets when it is picked, and
//! the matches index behind the chip sizes.

use super::*;
use crate::screens::explorer_filter::{self, FilterIndex};

/// What the index was built from: when the scan finished, its size and its file count.
pub(super) type IndexKey = (Option<u64>, u64, u64);

impl NativeCleanup {
    /// Turn a chip on without reading anything. The native table follows the tool chips and
    /// AI models.
    pub(crate) fn set_filter(&mut self, filter: Filter) {
        self.filter = filter;
        match filter {
            Filter::Tool(pane) => self.pane = pane,
            Filter::AiModels => self.pane = Pane::Models,
            _ => {}
        }
    }

    /// The matches behind the chips, once the saved scan has been indexed.
    pub(crate) fn index(&self) -> Option<&FilterIndex> {
        self.index.as_ref().map(|(_, index)| index)
    }

    /// The tool whose table the Explorer shows below the disk rows.
    pub(crate) fn tool_pane(&self) -> Pane {
        self.pane
    }

    /// Listed size of one tool, once its CLI has been read.
    pub(crate) fn tool_bytes(&self, pane: Pane) -> Option<u64> {
        let listing = self.panes[&pane].listing.as_ref()?;
        Some(
            listing
                .items
                .iter()
                .filter_map(|item| item.bytes)
                .fold(0_u64, u64::saturating_add),
        )
    }

    /// Shot tour: a made-up listing for `pane`, so the picked chip reads nothing.
    #[cfg(debug_assertions)]
    pub(crate) fn fake_tool_listing(&mut self, pane: Pane) {
        let item = |id: &str, name: &str, kind: Kind, bytes: u64, status: &str| Item {
            id: id.to_owned(),
            name: name.to_owned(),
            kind,
            bytes: Some(bytes),
            usage: None,
            status: status.to_owned(),
            scope: Some("desktop-linux".to_owned()),
            path: None,
            selected: false,
            enabled: true,
        };
        let gb = 1_u64 << 30;
        let items = vec![
            item("sha256:1a2b", "postgres:16", Kind::Image, 4 * gb, "Unused"),
            item(
                "sha256:3c4d",
                "node:22-alpine",
                Kind::Image,
                2 * gb,
                "Unused",
            ),
            item("web-1", "web-1", Kind::Container, gb / 4, "Stopped"),
            item("pgdata", "pgdata", Kind::Volume, 6 * gb, "Not in use"),
            item(
                "cache",
                "Build cache",
                Kind::BuildCache,
                9 * gb,
                "Older than 7 days",
            ),
        ];
        self.panes.get_mut(&pane).expect("all panes exist").listing = Some(Listing {
            items,
            note: "Image sizes use unique layers where available.".to_owned(),
            complete: true,
            access: Vec::new(),
        });
    }

    /// The channel of a tool's running read, for tests that count reads.
    #[cfg(test)]
    pub(crate) fn reading_rx(&self, pane: Pane) -> Option<Receiver<ListingMsg>> {
        self.panes[&pane].rx.clone()
    }

    /// True once the shown tool has been read, or is being read.
    pub(crate) fn tool_started(&self) -> bool {
        let state = self.active();
        state.listing.is_some() || state.rx.is_some()
    }

    /// True while the shown tool is being read and nothing is listed yet.
    pub(crate) fn tool_reading(&self) -> bool {
        let state = self.active();
        state.listing.is_none() && state.rx.is_some()
    }
}

impl SweepLoomApp {
    /// A chip was clicked. A tool chip reads its CLI once, the first time it is picked; every
    /// later read is its Refresh button.
    pub(crate) fn pick_filter(&mut self, filter: Filter) {
        self.native_cleanup.set_filter(filter);
        if let Filter::Tool(pane) = filter
            && self.native_cleanup.panes[&pane].needs_scan()
        {
            self.refresh_native_pane(pane);
        }
    }

    /// The "List Ollama models" button: one read of Ollama and the model folders.
    pub(crate) fn list_models(&mut self) {
        if self.native_cleanup.panes[&Pane::Models].needs_scan() {
            self.refresh_native_pane(Pane::Models);
        }
    }

    /// Index the saved scan for the chips when it is new. A scan that did not change costs one
    /// comparison; nothing here reads the disk.
    pub(crate) fn ensure_index(&mut self) {
        let Some(report) = &self.inventory else {
            self.native_cleanup.index = None;
            return;
        };
        let key = (
            self.inventory_at,
            report.tree.disk_bytes(),
            report.tree.files,
        );
        if self
            .native_cleanup
            .index
            .as_ref()
            .is_some_and(|(built, _)| *built == key)
        {
            return;
        }
        let index = explorer_filter::build(report, &self.locations.home);
        self.native_cleanup.index = Some((key, index));
    }
}
