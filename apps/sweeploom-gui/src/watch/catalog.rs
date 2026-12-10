//! The rule catalog: static text and requirements for every Watch rule (W.3).
//! P0 ships the type and an empty list; the engine package fills it in.

use super::types::Family;

/// What a rule needs before it can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Needs {
    /// Byte counts, which only an administrator can read.
    pub admin: bool,
    /// Windows only.
    pub windows: bool,
    /// The full edition: the App Store edition cannot see other apps.
    pub full_edition: bool,
}

impl Needs {
    /// Nothing special.
    pub(crate) const NONE: Self = Self {
        admin: false,
        windows: false,
        full_edition: false,
    };
}

/// One catalog entry. In memory an alert points at its `&'static Rule`; on
/// disk it stores `id` and `by_id` maps it back.
#[derive(Debug)]
pub(crate) struct Rule {
    /// Stable id such as `net.beacon`.
    pub id: &'static str,
    /// Network, Apps or Files.
    pub family: Family,
    /// Title template; says only what was observed.
    pub title: &'static str,
    /// Why this matters.
    pub why: &'static str,
    /// Often harmless when.
    pub false_pos: &'static str,
    /// Data source, for the Rules table.
    pub data: &'static str,
    /// Requirements.
    pub needs: Needs,
}

impl PartialEq for Rule {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Eq for Rule {}

/// Every rule, in catalog order.
pub(crate) static RULES: &[Rule] = &[];

/// Map a stored id back to its rule. Unknown ids (renamed or removed rules) are `None`.
pub(crate) fn by_id(id: &str) -> Option<&'static Rule> {
    RULES.iter().find(|rule| rule.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_found_again() {
        for (at, rule) in RULES.iter().enumerate() {
            assert!(RULES[..at].iter().all(|earlier| earlier.id != rule.id));
            assert_eq!(by_id(rule.id), Some(rule));
        }
    }

    #[test]
    fn an_unknown_id_maps_to_nothing() {
        assert!(by_id("no.such.rule").is_none());
    }
}
