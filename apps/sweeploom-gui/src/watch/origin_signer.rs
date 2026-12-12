//! Who must have signed a program that anchors an agent session. A valid
//! signature alone proves nothing about *which* program it is: a signed binary
//! of any vendor can be copied into a user-writable folder and renamed
//! `claude.exe`. So a session's anchor is trusted only when its signer is the
//! publisher of the program its name claims.

use super::super::allow::Identity;
use super::super::lineage::Node;
use super::super::places::norm_name;

/// `(allowlist entry, image name, signer words)`; the image name is lower case
/// without `.exe` and `*` stands for every name of the entry. A signer matches
/// when its name contains one of the words, ignoring case.
const PINS: &[(&str, &str, &[&str])] = &[
    ("agents", "claude", &["anthropic"]),
    ("agents", "codex", &["openai"]),
    ("agents", "gemini", &["google"]),
    ("agents", "cursor-agent", &["anysphere"]),
    ("vscode", "*", &["microsoft"]),
    ("ai-editors", "cursor", &["anysphere"]),
    ("ai-editors", "windsurf", &["codeium", "exafunction"]),
    ("ai-editors", "zed", &["zed industries"]),
    // An agent that runs as a script host: the host's own publisher.
    ("node", "*", &["openjs", "node.js foundation"]),
    ("python", "*", &["python software foundation"]),
    ("js-tools", "deno", &["deno land"]),
];

/// The signer words a session anchor `node` must carry, if one is known.
fn expected(node: &Node) -> Option<&'static [&'static str]> {
    let Identity::Verified(entry) = node.ident else {
        return None;
    };
    let name = norm_name(&node.name);
    PINS.iter()
        .find(|(id, pinned, _)| *id == entry.id && (*pinned == "*" || *pinned == name))
        .map(|(_, _, words)| *words)
}

/// True when `publisher` (a valid signature's signer) may stand behind `node`.
/// Only session anchors are pinned: an anchor with no known publisher can
/// never be confirmed, and any other link keeps the plain "valid signature".
pub(crate) fn fits(node: &Node, publisher: &str) -> bool {
    if !node.top {
        return true;
    }
    let signer = publisher.to_lowercase();
    expected(node).is_some_and(|words| words.iter().any(|word| signer.contains(word)))
}
