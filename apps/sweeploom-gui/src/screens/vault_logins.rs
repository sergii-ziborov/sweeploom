//! Quick Fill rules of a Login item: what a rule means, the typing recipe as three checkboxes, and
//! how a rule is added. Pure helpers; the chips and boxes are drawn by the detail and edit panes.
//! (The module name is kept because `screens/mod.rs` declares it.)

use sweeploom_autofill::DEFAULT_SEQUENCE;

/// A login can have this many rules.
pub(crate) const MAX_TARGETS: usize = 16;

/// The typing recipe, as the three boxes of A.9.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Recipe {
    /// Type the username first.
    pub username: bool,
    /// Press Tab between the username and the password.
    pub tab: bool,
    /// Press Enter after the password.
    pub enter: bool,
}

impl Default for Recipe {
    fn default() -> Self {
        Self {
            username: true,
            tab: true,
            enter: false,
        }
    }
}

impl Recipe {
    /// The recipe text for these boxes. `None` means the default one, which is stored as nothing.
    #[must_use]
    pub(crate) fn build(self) -> Option<String> {
        let text = self.text();
        (text != DEFAULT_SEQUENCE).then_some(text)
    }

    fn text(self) -> String {
        let mut text = String::new();
        if self.username {
            text.push_str("{USERNAME}");
            if self.tab {
                text.push_str("{TAB}");
            }
        }
        text.push_str("{PASSWORD}");
        if self.enter {
            text.push_str("{ENTER}");
        }
        text
    }

    /// The boxes for a stored recipe. `None` when it is a custom recipe the boxes cannot show.
    #[must_use]
    pub(crate) fn parse(sequence: Option<&str>) -> Option<Self> {
        let Some(text) = sequence else {
            return Some(Self::default());
        };
        let mut all = Vec::new();
        for username in [true, false] {
            for tab in [true, false] {
                for enter in [false, true] {
                    if username || !tab {
                        all.push(Self {
                            username,
                            tab,
                            enter,
                        });
                    }
                }
            }
        }
        all.into_iter().find(|recipe| recipe.text() == text)
    }

    /// "username, Tab, password" style summary for the detail pane.
    #[must_use]
    pub(crate) fn summary(self) -> String {
        let mut parts = Vec::new();
        if self.username {
            parts.push("username");
            if self.tab {
                parts.push("Tab");
            }
        }
        parts.push("password");
        if self.enter {
            parts.push("Enter");
        }
        parts.join(" \u{2192} ")
    }
}

/// What a rule means, for its tooltip.
#[must_use]
pub(crate) fn explain(rule: &str) -> String {
    let rule = rule.trim();
    if let Some(site) = rule.strip_prefix("site:") {
        format!("{rule}: fills when a browser shows {}", site.trim())
    } else if let Some(app) = rule.strip_prefix("app:") {
        format!("{rule}: fills into the program {}", app.trim())
    } else if let Some(text) = rule.strip_prefix("title:") {
        format!(
            "{rule}: fills when the window title contains \"{}\"",
            text.trim()
        )
    } else {
        format!("{rule}: fills when the window or site matches")
    }
}

/// A rule the person typed, or why it is not one.
pub(crate) fn clean_rule(text: &str, existing: &[String]) -> Result<String, &'static str> {
    let rule = text.trim();
    if rule.is_empty() {
        return Err("Type a rule such as site:example.com.");
    }
    if rule.chars().count() > 200 || rule.chars().any(char::is_control) {
        return Err("That rule is not valid.");
    }
    if existing.iter().any(|have| have.eq_ignore_ascii_case(rule)) {
        return Err("That rule is already there.");
    }
    if existing.len() >= MAX_TARGETS {
        return Err("A login can have 16 rules.");
    }
    Ok(rule.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_recipe_is_stored_as_nothing() {
        assert_eq!(Recipe::default().build(), None);
        assert_eq!(Recipe::parse(None), Some(Recipe::default()));
    }

    #[test]
    fn every_box_combination_round_trips() {
        for username in [true, false] {
            for tab in [true, false] {
                for enter in [true, false] {
                    if !username && tab {
                        continue;
                    }
                    let recipe = Recipe {
                        username,
                        tab,
                        enter,
                    };
                    assert_eq!(
                        Recipe::parse(recipe.build().as_deref()),
                        Some(recipe),
                        "{recipe:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_custom_recipe_cannot_be_shown_as_boxes() {
        assert_eq!(Recipe::parse(Some("{PASSWORD}{TAB}{TAB}")), None);
        assert_eq!(
            Recipe::parse(Some("{USERNAME}{TAB}{PASSWORD}{ENTER}")),
            Some(Recipe {
                username: true,
                tab: true,
                enter: true
            })
        );
    }

    #[test]
    fn rules_are_explained_and_cleaned() {
        assert!(explain("site:github.com").contains("browser shows github.com"));
        assert!(explain("app:FortiClient.exe").contains("FortiClient.exe"));
        assert!(explain("title:Sign in").contains("Sign in"));
        let have = vec!["site:github.com".to_owned()];
        assert!(clean_rule("  ", &have).is_err());
        assert!(clean_rule("SITE:github.com", &have).is_err());
        assert_eq!(clean_rule(" app:A.exe ", &have).unwrap(), "app:A.exe");
    }
}
