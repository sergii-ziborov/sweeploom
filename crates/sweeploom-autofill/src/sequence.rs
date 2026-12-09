//! The auto-type sequence language, for example `{USERNAME}{TAB}{PASSWORD}`.

/// One thing to type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The login's username.
    Username,
    /// The login's password.
    Password,
    /// The Tab key.
    Tab,
    /// The Enter key.
    Enter,
    /// Pause, in milliseconds (at most 5000).
    Delay(u32),
    /// Literal text.
    Text(String),
}

/// Username, Tab, password.
pub const DEFAULT_SEQUENCE: &str = "{USERNAME}{TAB}{PASSWORD}";

const MAX_DELAY_MS: u32 = 5000;

/// Parse a sequence. Tokens: `{USERNAME}` `{PASSWORD}` `{TAB}` `{ENTER}`
/// `{DELAY n}` (case-insensitive); `{{}` and `{}}` are literal braces.
pub fn parse_sequence(text: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        if let Some(after) = rest.strip_prefix("{{}") {
            plain.push('{');
            rest = after;
        } else if let Some(after) = rest.strip_prefix("{}}") {
            plain.push('}');
            rest = after;
        } else if first == '{' {
            let end = rest.find('}').ok_or("unclosed { in the sequence")?;
            flush(&mut plain, &mut steps);
            steps.push(token(&rest[1..end])?);
            rest = &rest[end + 1..];
        } else {
            plain.push(first);
            rest = &rest[first.len_utf8()..];
        }
    }
    flush(&mut plain, &mut steps);
    Ok(steps)
}

fn flush(plain: &mut String, steps: &mut Vec<Step>) {
    if !plain.is_empty() {
        steps.push(Step::Text(std::mem::take(plain)));
    }
}

fn token(inner: &str) -> Result<Step, String> {
    let upper = inner.trim().to_uppercase();
    let mut words = upper.split_whitespace();
    let name = words.next().unwrap_or("");
    let arg = words.next();
    let extra = words.next().is_some();
    match (name, arg, extra) {
        ("USERNAME", None, _) => Ok(Step::Username),
        ("PASSWORD", None, _) => Ok(Step::Password),
        ("TAB", None, _) => Ok(Step::Tab),
        ("ENTER", None, _) => Ok(Step::Enter),
        ("DELAY", Some(n), false) => n
            .parse::<u32>()
            .map(|ms| Step::Delay(ms.min(MAX_DELAY_MS)))
            .map_err(|_| format!("{{DELAY}} needs a number of milliseconds, got {n}")),
        _ => Err(format!("unknown token {{{}}}", inner.trim())),
    }
}

#[cfg(test)]
#[path = "sequence_tests.rs"]
mod tests;
