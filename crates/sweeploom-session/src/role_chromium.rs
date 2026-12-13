//! Roles of Chromium-family processes: `--type=`, `--utility-sub-type=` and a
//! few flags Electron apps add.

use super::{Role, RoleKind};

/// Value of `--name=value`, or of `--name value`.
pub(super) fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let prefix = format!("{name}=");
    args.iter().enumerate().find_map(|(index, arg)| {
        if let Some(value) = arg.strip_prefix(&prefix) {
            return Some(value.trim_matches('"'));
        }
        (arg == name)
            .then(|| args.get(index + 1))
            .flatten()
            .map(|value| value.trim_matches('"'))
            .filter(|value| !value.starts_with('-'))
    })
}

fn has(args: &[String], name: &str) -> bool {
    args.iter()
        .any(|arg| arg == name || arg.starts_with(&format!("{name}=")))
}

/// Role from `--type=`, or `None` when the line has none.
pub(super) fn from_args(args: &[String], browser: bool) -> Option<Role> {
    let kind = flag(args, "--type")?;
    let found = match kind {
        "renderer" => renderer(args, browser),
        "gpu-process" => Role::new(RoleKind::Gpu, browser),
        "crashpad-handler" => Role::new(RoleKind::Crashpad, browser),
        "zygote" => Role::new(RoleKind::Zygote, browser),
        "utility" => utility(args, browser),
        "ppapi" | "ppapi-broker" => Role::new(RoleKind::Plugin, browser),
        "extensionHost" => service("Extension host", browser),
        "ptyHost" => service("Terminal host", browser),
        "fileWatcher" => service("File watcher", browser),
        "shared-process" => service("Shared process", browser),
        "broker" => Role::named(RoleKind::Utility, browser, "broker"),
        other => Role::named(RoleKind::Utility, browser, other),
    };
    Some(found)
}

fn service(name: &str, browser: bool) -> Role {
    Role::named(RoleKind::Service, browser, name)
}

fn renderer(args: &[String], browser: bool) -> Role {
    if has(args, "--extension-process") {
        Role::new(RoleKind::Extension, browser)
    } else if has(args, "--vscode-window-config") {
        Role::new(RoleKind::Window, browser)
    } else {
        Role::new(RoleKind::Renderer, browser)
    }
}

fn utility(args: &[String], browser: bool) -> Role {
    let Some(sub) = flag(args, "--utility-sub-type") else {
        return Role::new(RoleKind::Utility, browser);
    };
    let tail = sub.rsplit('.').next().unwrap_or(sub);
    let lower = sub.to_ascii_lowercase();
    let kind = if lower.contains("networkservice") {
        RoleKind::Network
    } else if lower.contains("storageservice") {
        RoleKind::Storage
    } else if lower.contains("audioservice") {
        RoleKind::Audio
    } else if lower.contains("videocapture") {
        RoleKind::Video
    } else if lower.contains("nodeservice") {
        return service("Node service", browser);
    } else {
        return Role::named(RoleKind::Utility, browser, &humanize(tail));
    };
    Role::new(kind, browser)
}

/// `DataDecoderService` to `data decoder`: spaces at humps, a trailing
/// `Service` dropped.
fn humanize(name: &str) -> String {
    let name = name.strip_suffix("Service").unwrap_or(name);
    let mut out = String::new();
    for (index, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() && index > 0 {
            out.push(' ');
        }
        out.push(ch.to_ascii_lowercase());
    }
    if out.is_empty() {
        name.to_ascii_lowercase()
    } else {
        out
    }
}

/// A process with no `--type`: the browser, or the main process of an app.
pub(super) fn main(args: &[String], browser: bool) -> Role {
    if let Some(helper) = language_server(args, browser) {
        return helper;
    }
    let mut role = Role::new(
        if browser {
            RoleKind::Browser
        } else {
            RoleKind::Main
        },
        browser,
    );
    if browser && let Some(url) = flag(args, "--app") {
        role.site = host(url);
    }
    role
}

/// Editors start language servers through their own executable.
fn language_server(args: &[String], browser: bool) -> Option<Role> {
    let joined = args.join(" ").to_ascii_lowercase();
    if has(args, "--clientProcessId") || joined.contains("--node-ipc") {
        return Some(service("Language server", browser));
    }
    if joined.contains("tsserver") {
        return Some(service("TypeScript server", browser));
    }
    None
}

/// Host of an `http(s)` URL.
fn host(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or(url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    (!host.is_empty()).then(|| host.to_ascii_lowercase())
}
