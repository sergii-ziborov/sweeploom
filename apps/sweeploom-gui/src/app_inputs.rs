//! Small groups of app state that used to be loose fields of `SweepLoomApp`: one sort per
//! table, and the three "free this much" inputs. Grouping them keeps `build` under the
//! function budget.

use crate::sort::Sort;

/// The sort of every table that has a clickable header.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sorts {
    /// Sessions.
    pub session: Sort,
    /// Project output.
    pub review: Sort,
    /// Projects.
    pub project: Sort,
    /// AI stores.
    pub ai: Sort,
    /// Folder explorer.
    pub explorer: Sort,
    /// Raw process tree.
    pub process: Sort,
    /// History.
    pub history: Sort,
}

impl Default for Sorts {
    fn default() -> Self {
        let size = Sort::size_desc();
        Self {
            session: size,
            review: size,
            project: size,
            ai: size,
            explorer: size,
            process: size,
            history: size,
        }
    }
}

/// The text boxes of the "free this much" planners (typed text, parsed when applied).
#[derive(Clone, Debug)]
pub(crate) struct Targets {
    /// Disk to free, in GB.
    pub free_gb: String,
    /// Memory to free, in GB.
    pub free_ram_gb: String,
    /// CPU to give back, in percent.
    pub reduce_cpu: String,
}

impl Default for Targets {
    fn default() -> Self {
        Self {
            free_gb: "1".to_owned(),
            free_ram_gb: "2".to_owned(),
            reduce_cpu: "10".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_what_the_app_started_with() {
        let sorts = Sorts::default();
        assert_eq!(sorts.session, Sort::size_desc());
        assert_eq!(sorts.history, Sort::size_desc());
        let targets = Targets::default();
        assert_eq!(
            (
                targets.free_gb.as_str(),
                targets.free_ram_gb.as_str(),
                targets.reduce_cpu.as_str()
            ),
            ("1", "2", "10")
        );
    }
}
