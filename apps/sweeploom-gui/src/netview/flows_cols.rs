//! Which columns the flows table shows at a given width, and how wide.

use super::flow_rows::FlowCol;

const LAST: f32 = 92.0;
const FIRST: f32 = 84.0;
const PROCESS: f32 = 160.0;
const PROTO: f32 = 48.0;
const SERVICE: f32 = 84.0;
const LOCAL: f32 = 170.0;
const REMOTE: f32 = 170.0;
/// The Host column takes what is left, but never less than this.
pub(crate) const HOST_MIN: f32 = 110.0;
const STATE: f32 = 96.0;
const AGE: f32 = 56.0;
const BYTES: f32 = 72.0;
const IO: f32 = 146.0;

/// Which optional columns are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cols {
    /// Process column (screen table, session scope `All`).
    pub process: bool,
    /// Protocol column.
    pub proto: bool,
    /// Age column.
    pub age: bool,
    /// Rate column (with the byte columns).
    pub rate: bool,
    /// First-seen column.
    pub first: bool,
    /// Service column.
    pub service: bool,
    /// Local address column.
    pub local: bool,
    /// In, Out and Rate (the OS counts bytes per connection).
    pub bytes: bool,
    /// In and Out share one column.
    pub merge_io: bool,
}

/// One shown column. `width` is `None` for the Host column that takes the rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slot {
    /// Which column.
    pub col: FlowCol,
    /// Fixed width in points.
    pub width: Option<f32>,
}

impl Cols {
    /// Shown columns, left to right.
    pub(crate) fn slots(&self) -> Vec<Slot> {
        let fixed = |col, width| Slot {
            col,
            width: Some(width),
        };
        let mut slots = vec![fixed(FlowCol::Last, LAST)];
        if self.first {
            slots.push(fixed(FlowCol::First, FIRST));
        }
        if self.process {
            slots.push(fixed(FlowCol::Process, PROCESS));
        }
        if self.proto {
            slots.push(fixed(FlowCol::Proto, PROTO));
        }
        if self.service {
            slots.push(fixed(FlowCol::Service, SERVICE));
        }
        if self.local {
            slots.push(fixed(FlowCol::Local, LOCAL));
        }
        slots.push(fixed(FlowCol::Remote, REMOTE));
        slots.push(Slot {
            col: FlowCol::Host,
            width: None,
        });
        slots.push(fixed(FlowCol::State, STATE));
        if self.age {
            slots.push(fixed(FlowCol::Age, AGE));
        }
        if self.bytes {
            if self.merge_io {
                slots.push(fixed(FlowCol::In, IO));
            } else {
                slots.push(fixed(FlowCol::In, BYTES));
                slots.push(fixed(FlowCol::Out, BYTES));
            }
            if self.rate {
                slots.push(fixed(FlowCol::Rate, BYTES));
            }
        }
        slots
    }

    /// Width the shown columns need, with the Host column at its minimum.
    pub(crate) fn needed(&self) -> f32 {
        self.slots()
            .iter()
            .map(|slot| slot.width.unwrap_or(HOST_MIN))
            .sum()
    }
}

/// Drop order when the table is narrower than the columns: Local, First, then
/// (bytes mode) Out merges into In, then Service, Age, Proto, Rate and
/// the byte columns. Last active, Remote, Host and State never drop. Without
/// byte counts Last active of an open flow is the moment it appeared, which is
/// its Age, so Age is not shown at all.
#[must_use]
pub(crate) fn pick(width: f32, process: bool, bytes: bool) -> Cols {
    let mut cols = Cols {
        process,
        proto: true,
        age: bytes,
        rate: true,
        first: true,
        service: true,
        local: true,
        bytes,
        merge_io: false,
    };
    if cols.needed() > width {
        cols.local = false;
    }
    if cols.needed() > width {
        cols.first = false;
    }
    if bytes && cols.needed() > width {
        cols.merge_io = true;
    }
    if cols.needed() > width {
        cols.service = false;
    }
    // At the smallest window only the columns that identify a flow stay.
    if cols.needed() > width {
        cols.age = false;
    }
    if cols.needed() > width {
        cols.proto = false;
    }
    if cols.needed() > width {
        cols.rate = false;
    }
    if cols.needed() > width {
        cols.bytes = false;
    }
    cols
}

/// Header text of a column.
#[must_use]
pub(crate) fn title(col: FlowCol, merged: bool) -> &'static str {
    match col {
        FlowCol::Last => "Last active",
        FlowCol::First => "First",
        FlowCol::Process => "Process",
        FlowCol::Proto => "Proto",
        FlowCol::Service => "Service",
        FlowCol::Local => "Local",
        FlowCol::Remote => "Remote",
        FlowCol::Host => "Host",
        FlowCol::State => "State",
        FlowCol::Age => "Age",
        FlowCol::In if merged => "In / Out",
        FlowCol::In => "In",
        FlowCol::Out => "Out",
        FlowCol::Rate => "Rate",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(cols: &Cols) -> Vec<FlowCol> {
        cols.slots().iter().map(|slot| slot.col).collect()
    }

    #[test]
    fn a_wide_table_shows_everything() {
        let cols = pick(1400.0, true, true);
        assert!(cols.local && cols.first && cols.service && !cols.merge_io);
        assert!(shown(&cols).contains(&FlowCol::Out));
    }

    #[test]
    fn columns_drop_in_the_documented_order_at_760() {
        // The modal minimum leaves about 720 points for the table.
        let plain = pick(720.0, false, false);
        // Without bytes there is no Age column, so First still fits.
        assert!(!plain.local && plain.first && plain.service);
        let with_process = pick(720.0, true, false);
        assert!(!with_process.local && !with_process.first && !with_process.service);
        let bytes = pick(720.0, false, true);
        assert!(!bytes.local && bytes.merge_io);
        // The smallest window leaves 620: only what identifies a flow stays.
        let smallest = pick(620.0, true, true);
        assert!(!smallest.bytes && !smallest.proto && !smallest.age);
        assert_eq!(
            shown(&smallest),
            [
                FlowCol::Last,
                FlowCol::Process,
                FlowCol::Remote,
                FlowCol::Host,
                FlowCol::State
            ]
        );
        assert!(
            smallest.needed() - HOST_MIN + 60.0 <= 620.0,
            "the host keeps 60 points"
        );
        for cols in [plain, with_process, bytes] {
            let shown = shown(&cols);
            assert!(shown.contains(&FlowCol::Remote) && shown.contains(&FlowCol::Host));
        }
    }

    #[test]
    fn local_goes_before_first_before_service() {
        let all = pick(10_000.0, false, false);
        let width = all.needed();
        assert!(pick(width - 1.0, false, false).first);
        assert!(!pick(width - 1.0, false, false).local);
        let no_local = pick(width - LOCAL - 1.0, false, false);
        assert!(!no_local.first && no_local.service);
    }
}

#[cfg(test)]
mod age_tests {
    use super::*;

    #[test]
    fn age_needs_byte_counts_to_say_anything_new() {
        // Without them Last active of an open flow is the moment it appeared.
        assert!(!pick(1400.0, true, false).age);
        assert!(pick(1400.0, true, true).age);
    }
}
