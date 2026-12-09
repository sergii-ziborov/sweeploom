//! Header tab collapse: which parts of the strip survive a narrow window.
//!
//! Pure functions. The widest mode that fits wins; moving to a roomier mode
//! needs 24 px to spare and the current mode held for two seconds.

/// Horizontal padding inside a tab.
pub(super) const PAD: f32 = 8.0;
/// Tab icon edge.
pub(super) const ICON: f32 = 14.0;
/// Gap between icon, label and badge.
pub(super) const GAP: f32 = 6.0;
/// Gap between tabs.
pub(super) const TAB_GAP: f32 = 2.0;
/// Width of an icon-only tab and of the overflow button.
pub(super) const SLIM: f32 = 34.0;
/// Spare room a roomier mode needs before the strip switches to it.
const SPARE: f32 = 24.0;
/// Seconds a mode is held before the strip may get roomier.
const HOLD: f64 = 2.0;

/// How much of each tab is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    /// Icon, label and badge on every tab.
    Full,
    /// Badge only on the selected tab.
    SelectedBadge,
    /// Icon and label only.
    NoBadges,
    /// The selected tab keeps its label; the others show an icon.
    IconsOnly,
    /// As `IconsOnly`, and the last `n` other tabs move into a menu.
    Overflow(usize),
}

impl Fit {
    fn at_rank(rank: usize) -> Self {
        match rank {
            0 => Self::Full,
            1 => Self::SelectedBadge,
            2 => Self::NoBadges,
            3 => Self::IconsOnly,
            n => Self::Overflow(n - 3),
        }
    }

    pub(super) fn rank(self) -> usize {
        match self {
            Self::Full => 0,
            Self::SelectedBadge => 1,
            Self::NoBadges => 2,
            Self::IconsOnly => 3,
            Self::Overflow(n) => 3 + n,
        }
    }
}

/// Mode in force, when it started and which tab set it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FitState {
    /// Current mode.
    pub mode: Fit,
    /// Time the mode took effect, in seconds.
    pub since: f64,
    /// Signature of the tab set; a different set restarts the hold.
    pub sig: u64,
}

/// Measured width of one tab's parts.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TabW {
    /// Label text width.
    pub label: f32,
    /// Badge pill width including its padding, `0` without a badge.
    pub badge: f32,
}

/// Every tab of the strip plus the selected index.
#[derive(Clone, Debug)]
pub(crate) struct TabWidths {
    /// One entry per tab.
    pub tabs: Vec<TabW>,
    /// Index of the selected tab.
    pub selected: usize,
}

impl TabWidths {
    /// Width of tab `i` when drawn with its label.
    pub(super) fn labelled(&self, i: usize, badge: bool) -> f32 {
        let tab = self.tabs[i];
        let badge = if badge && tab.badge > 0.0 {
            GAP + tab.badge
        } else {
            0.0
        };
        2.0 * PAD + ICON + GAP + tab.label + badge
    }

    /// Indices moved into the overflow menu for `mode`.
    pub(super) fn hidden(&self, mode: Fit) -> Vec<usize> {
        let Fit::Overflow(n) = mode else {
            return Vec::new();
        };
        (0..self.tabs.len())
            .rev()
            .filter(|&i| i != self.selected)
            .take(n)
            .collect()
    }

    /// Width tab `i` takes in `mode`; `0` when it is in the menu.
    pub(super) fn width_in(&self, i: usize, mode: Fit) -> f32 {
        let selected = i == self.selected;
        match mode {
            Fit::Full => self.labelled(i, true),
            Fit::SelectedBadge => self.labelled(i, selected),
            Fit::NoBadges => self.labelled(i, false),
            Fit::IconsOnly | Fit::Overflow(_) if selected => self.labelled(i, false),
            Fit::IconsOnly => SLIM,
            Fit::Overflow(_) if self.hidden(mode).contains(&i) => 0.0,
            Fit::Overflow(_) => SLIM,
        }
    }

    /// Strip width `mode` needs.
    pub(crate) fn required(&self, mode: Fit) -> f32 {
        let hidden = self.hidden(mode);
        let shown: Vec<f32> = (0..self.tabs.len())
            .filter(|i| !hidden.contains(i))
            .map(|i| self.width_in(i, mode))
            .collect();
        let more = if hidden.is_empty() {
            0.0
        } else {
            SLIM + TAB_GAP
        };
        shown.iter().sum::<f32>() + TAB_GAP * shown.len().saturating_sub(1) as f32 + more
    }

    pub(super) fn tightest(&self, available: f32) -> Fit {
        let modes = [Fit::Full, Fit::SelectedBadge, Fit::NoBadges, Fit::IconsOnly];
        if let Some(mode) = modes.into_iter().find(|&m| self.required(m) <= available) {
            return mode;
        }
        let most = self.tabs.len().saturating_sub(1).max(1);
        (1..=most)
            .map(Fit::Overflow)
            .find(|&m| self.required(m) <= available)
            .unwrap_or(Fit::Overflow(most))
    }
}

/// Next state: tighter modes apply at once, roomier ones only after the hold.
pub(crate) fn fit(
    widths: &TabWidths,
    available: f32,
    prev: Option<FitState>,
    now: f64,
    sig: u64,
) -> FitState {
    let want = widths.tightest(available);
    let fresh = FitState {
        mode: want,
        since: now,
        sig,
    };
    let Some(prev) = prev.filter(|prev| prev.sig == sig) else {
        return fresh;
    };
    if want.rank() > prev.mode.rank() {
        return fresh;
    }
    if now - prev.since < HOLD {
        return prev;
    }
    // Roomier: the widest mode between the wanted one and now that keeps 24 px spare.
    (want.rank()..prev.mode.rank())
        .map(Fit::at_rank)
        .find(|&mode| widths.required(mode) + SPARE <= available)
        .map_or(prev, |mode| FitState {
            mode,
            since: now,
            sig,
        })
}
