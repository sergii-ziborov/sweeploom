//! What a helper process of a multi-process app does, read from its command
//! line: Chromium-family browsers, Electron apps and Firefox.
//!
//! Nothing here reads a page, a tab or a URL. A renderer is never tied to a
//! site: its command line does not name one, so it is "site unknown".

use std::path::Path;

use sweeploom_core::{BrowserPart, ProcessSnapshot, browser_identity};

#[path = "role_chromium.rs"]
mod chromium;
#[path = "role_firefox.rs"]
mod firefox;

/// The job of one process inside its app.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoleKind {
    /// The browser's own process: UI, tab strip, profile.
    Browser,
    /// The main process of an Electron app.
    Main,
    /// GPU process.
    Gpu,
    /// Network service.
    Network,
    /// Storage service.
    Storage,
    /// Audio service.
    Audio,
    /// Video capture or media decoding.
    Video,
    /// Chromium renderer: a tab, a frame, or an app window.
    Renderer,
    /// Firefox content process.
    Tab,
    /// Extension renderer.
    Extension,
    /// A window of an editor-style app.
    Window,
    /// Crash reporter.
    Crashpad,
    /// Fork server or zygote.
    Zygote,
    /// Plugin or media plugin.
    Plugin,
    /// An app's own service process, named in `Role::detail`.
    Service,
    /// Other utility process; `Role::detail` names it when the line does.
    Utility,
}

impl RoleKind {
    /// Short name for tables and legends.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Browser => "Browser",
            Self::Main => "Main",
            Self::Gpu => "GPU",
            Self::Network => "Network service",
            Self::Storage => "Storage",
            Self::Audio => "Audio",
            Self::Video => "Video",
            Self::Renderer => "Renderer",
            Self::Tab => "Tab content",
            Self::Extension => "Extension",
            Self::Window => "Window",
            Self::Crashpad => "Crashpad",
            Self::Zygote => "Zygote",
            Self::Plugin => "Plugin",
            Self::Service => "Service",
            Self::Utility => "Utility",
        }
    }
}

/// A process role, with what the command line adds to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Role {
    /// The role.
    pub kind: RoleKind,
    /// Sub-service or other name from the command line.
    pub detail: Option<String>,
    /// Host of an `--app=` window, the only site a command line states.
    pub site: Option<String>,
    /// The process belongs to a web browser, so a renderer there serves some
    /// site that the command line does not name.
    pub browser: bool,
}

impl Role {
    fn new(kind: RoleKind, browser: bool) -> Self {
        Self {
            kind,
            detail: None,
            site: None,
            browser,
        }
    }

    fn named(kind: RoleKind, browser: bool, detail: &str) -> Self {
        Self {
            detail: Some(detail.to_owned()),
            ..Self::new(kind, browser)
        }
    }

    /// Group label: `Renderer`, `Service`... A service shows its own name.
    #[must_use]
    pub fn label(&self) -> &str {
        match (&self.kind, &self.detail) {
            (RoleKind::Service, Some(detail)) => detail,
            (kind, _) => kind.label(),
        }
    }

    /// Full text for a table cell, e.g. `Renderer (site unknown)`.
    #[must_use]
    pub fn text(&self) -> String {
        let label = self.label();
        match self.kind {
            RoleKind::Renderer | RoleKind::Tab if self.browser && self.site.is_none() => {
                format!("{label} (site unknown)")
            }
            RoleKind::Service => label.to_owned(),
            _ => match self.site.as_ref().or(self.detail.as_ref()) {
                Some(note) => format!("{label} ({note})"),
                None => label.to_owned(),
            },
        }
    }

    /// One sentence for a hover: what the process is and what is not known.
    #[must_use]
    pub fn explain(&self) -> &'static str {
        match self.kind {
            RoleKind::Browser => "The browser's own process: window, tab strip and profile.",
            RoleKind::Main => "The app's main process.",
            RoleKind::Gpu => "Draws pages and windows on the graphics card.",
            RoleKind::Network => "Does the network requests of every tab.",
            RoleKind::Storage => "Reads and writes site storage: cookies and local data.",
            RoleKind::Audio => "Plays and captures sound.",
            RoleKind::Video => "Captures or decodes video.",
            RoleKind::Renderer if self.browser => {
                "Runs the pages of one or more tabs. The command line does not say which site."
            }
            RoleKind::Renderer => "Runs the pages or windows of the app.",
            RoleKind::Tab => "Runs web content. The command line does not say which site.",
            RoleKind::Extension => "Runs an extension.",
            RoleKind::Window => "Runs one window of the app.",
            RoleKind::Crashpad => "Sends crash reports. Idle until something crashes.",
            RoleKind::Zygote => "Starts other processes quickly.",
            RoleKind::Plugin => "Plugin host.",
            RoleKind::Service => "A service process of the app.",
            RoleKind::Utility => "A helper that does one job for the app.",
        }
    }
}

/// Role of `process`, or `None` when its command line says nothing about one.
#[must_use]
pub fn process_role(process: &ProcessSnapshot) -> Option<Role> {
    let stem = stem(process);
    let browser = browser_identity(process);
    let is_browser = browser.is_some_and(|item| item.part != BrowserPart::Service);
    let args = &process.command;
    if args
        .iter()
        .any(|arg| arg.eq_ignore_ascii_case("-contentproc"))
    {
        return firefox::role(args);
    }
    if stem.contains("crashpad") {
        return Some(Role::new(RoleKind::Crashpad, is_browser));
    }
    if let Some(found) = chromium::from_args(args, is_browser) {
        return Some(found);
    }
    if let Some(found) = safari_helper(&stem) {
        return Some(found);
    }
    if browser.is_some_and(|item| item.part == BrowserPart::Main) {
        return Some(chromium::main(args, true));
    }
    if is_embedder(&stem, process) {
        return Some(chromium::main(args, false));
    }
    None
}

/// Lowercase file stem of the executable, or of the process name.
fn stem(process: &ProcessSnapshot) -> String {
    let file = process
        .exe
        .as_deref()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .unwrap_or(&process.name);
    let lower = file.to_ascii_lowercase();
    lower.strip_suffix(".exe").unwrap_or(&lower).to_owned()
}

/// Executables of Electron and WebView apps whose main process has no
/// `--type` argument.
const EMBEDDERS: &[&str] = &[
    "chatgpt",
    "code",
    "code - insiders",
    "cursor",
    "windsurf",
    "slack",
    "teams",
    "ms-teams",
    "discord",
    "notion",
    "msedgewebview2",
    "electron",
];

fn is_embedder(stem: &str, process: &ProcessSnapshot) -> bool {
    EMBEDDERS.contains(&stem) || (stem == "claude" && is_claude_desktop(process))
}

/// Install folders of Claude Desktop. The Claude Code CLI has the same
/// executable stem, so the stem alone does not say which one this is.
const CLAUDE_DESKTOP_DIRS: &[&str] = &[
    "/anthropicclaude/",
    "/claude.app/contents/",
    "/windowsapps/claude_",
    "/windowsapps/anthropicpbc.claude",
];

/// Whether a `claude` process runs from a Claude Desktop install folder.
fn is_claude_desktop(process: &ProcessSnapshot) -> bool {
    let path = process
        .exe
        .as_deref()
        .and_then(|exe| exe.to_str())
        .or_else(|| process.command.first().map(String::as_str))
        .unwrap_or_default()
        .replace('\\', "/")
        .to_ascii_lowercase();
    CLAUDE_DESKTOP_DIRS.iter().any(|dir| path.contains(dir))
}

/// Safari and WebKit helpers carry their job in the process name.
fn safari_helper(stem: &str) -> Option<Role> {
    let kind = match stem {
        "com.apple.webkit.webcontent" => RoleKind::Tab,
        "com.apple.webkit.networking" => RoleKind::Network,
        "com.apple.webkit.gpu" => RoleKind::Gpu,
        _ => return None,
    };
    Some(Role::new(kind, true))
}

#[cfg(test)]
#[path = "role_tests.rs"]
mod tests;
