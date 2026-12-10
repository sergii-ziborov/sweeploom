//! Redaction before anything is persisted or copied (spec W.5).
//!
//! The sampler already hides the common secret flags. This pass adds what an
//! alert record needs: URL queries, bearer tokens, secret-looking `KEY=value`
//! pairs and long base64 runs, so `watch.json` and Copy report stay safe.

/// The replacement for a hidden value.
pub(crate) const HIDDEN: &str = "…";
/// Longest command line kept on a process card, in bytes.
pub(crate) const COMMAND_MAX: usize = 1024;
/// Longest base64 run kept.
const B64_KEEP: usize = 120;

const VALUE_FLAGS: &[&str] = &[
    "--token",
    "--password",
    "--pass",
    "--passwd",
    "--secret",
    "--api-key",
    "--apikey",
    "--access-token",
];

/// Redact free text: a command line or an evidence line.
pub(crate) fn text(input: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut hide_next: Option<bool> = None;
    for token in input.split_whitespace() {
        if let Some(numeric_ok) = hide_next.take() {
            if matches!(token.to_ascii_lowercase().as_str(), "bearer" | "basic") {
                hide_next = Some(false);
            }
            let numeric = !token.is_empty() && token.bytes().all(|b| b.is_ascii_digit());
            out.push(if numeric_ok && numeric {
                token.to_owned()
            } else {
                HIDDEN.to_owned()
            });
            continue;
        }
        let lower = token.to_ascii_lowercase();
        if let Some(flag) = VALUE_FLAGS
            .iter()
            .find(|flag| lower.starts_with(&format!("{flag}=")))
        {
            out.push(format!("{}={HIDDEN}", &token[..flag.len()]));
            continue;
        }
        if VALUE_FLAGS.contains(&lower.as_str())
            || matches!(lower.as_str(), "bearer" | "authorization:")
        {
            hide_next = Some(false);
            out.push(token.to_owned());
            continue;
        }
        if token == "-p" {
            hide_next = Some(true);
            out.push(token.to_owned());
            continue;
        }
        out.push(redact_token(token));
    }
    out.join(" ")
}

/// Redact a command line and cap it at [`COMMAND_MAX`] bytes.
pub(crate) fn command(input: &str) -> String {
    let mut text = text(input);
    if text.len() > COMMAND_MAX {
        let mut cut = COMMAND_MAX;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        text.push_str(HIDDEN);
    }
    text
}

/// Redact an address that may carry credentials or a query string: a PAC URL
/// or a proxy server (`user:pass@host:8080`, `http=h:80;https=h:80`).
pub(crate) fn url(input: &str) -> String {
    let hide_userinfo = |piece: &str| {
        let start = piece.find("://").map_or(0, |at| at + 3);
        let rest = &piece[start..];
        let host_end = rest.find(['/', '?']).unwrap_or(rest.len());
        match rest[..host_end].rfind('@') {
            Some(at) => format!("{}{HIDDEN}@{}", &piece[..start], &rest[at + 1..]),
            None => piece.to_owned(),
        }
    };
    text(input)
        .split(';')
        .map(|part| {
            part.split(' ')
                .map(hide_userinfo)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn redact_token(token: &str) -> String {
    if let Some((key, _)) = token.split_once('=') {
        let upper = key.to_ascii_uppercase();
        if ["TOKEN", "SECRET", "PASSWORD", "PWD"]
            .iter()
            .any(|word| upper.contains(word))
        {
            return format!("{key}={HIDDEN}");
        }
    }
    let token = match (token.find("://"), token.find('?')) {
        (Some(scheme), Some(query)) if query > scheme => format!("{}?{HIDDEN}", &token[..query]),
        _ => token.to_owned(),
    };
    cut_base64(&token)
}

/// Cut every base64 run longer than [`B64_KEEP`] characters.
fn cut_base64(token: &str) -> String {
    let is_b64 = |c: char| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '_' | '-');
    let mut out = String::with_capacity(token.len().min(256));
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        let count = run.chars().count();
        if count > B64_KEEP {
            out.extend(run.chars().take(B64_KEEP));
            out.push_str(&format!("{HIDDEN} ({count} chars)"));
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for c in token.chars() {
        if is_b64(c) {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_flags_and_their_values_are_hidden() {
        assert_eq!(text("app --token=abc run"), "app --token=… run");
        assert_eq!(text("app --password hunter2 x"), "app --password … x");
        assert_eq!(text("mysql -p hunter2 db"), "mysql -p … db");
        assert_eq!(text("server -p 8080"), "server -p 8080");
    }

    #[test]
    fn queries_bearer_and_secret_pairs_are_hidden() {
        assert_eq!(
            text("curl https://x.test/a?sig=1&k=2 -H Authorization: Bearer abc.def"),
            "curl https://x.test/a?… -H Authorization: … …"
        );
        assert_eq!(text("curl -H Bearer xyz"), "curl -H Bearer …");
        assert_eq!(
            text("API_TOKEN=abc DB_PWD=x PATH=/bin"),
            "API_TOKEN=… DB_PWD=… PATH=/bin"
        );
    }

    #[test]
    fn long_base64_runs_are_cut_with_their_length() {
        let run = "QUJD".repeat(50);
        let out = text(&format!("powershell -enc {run}"));
        assert!(out.starts_with("powershell -enc QUJD"));
        assert!(out.ends_with("… (200 chars)"), "{out}");
        assert!(out.len() < 160);
        let short = "QUJD".repeat(10);
        assert_eq!(text(&format!("x {short}")), format!("x {short}"));
    }

    #[test]
    fn commands_are_capped_at_one_kib() {
        let long = "a ".repeat(2000);
        let out = command(&long);
        assert!(out.len() <= COMMAND_MAX + HIDDEN.len());
        assert!(out.ends_with(HIDDEN));
    }
}
