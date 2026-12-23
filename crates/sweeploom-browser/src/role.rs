//! Chromium/Firefox process roles from the command line. Not tab attribution.

/// Role of one browser OS process.
#[must_use]
pub fn process_role(command: &[String]) -> &'static str {
    for part in command {
        let lower = part.to_ascii_lowercase();
        if let Some(kind) = lower.strip_prefix("--type=") {
            return match kind {
                "renderer" => "Renderer",
                "gpu-process" | "gpu" => "GPU",
                "utility" => "Utility",
                "crashpad-handler" | "crashpad" => "Crashpad",
                "extension" => "Extension",
                "plugin" | "ppapi" => "Plugin",
                "broker" => "Broker",
                "watcher" => "Watcher",
                "worker" | "dedicated-worker" => "Dedicated Worker",
                "shared-worker" => "Shared Worker",
                "service-worker" => "Service Worker",
                "prerender" => "Prerender",
                _ => "Helper",
            };
        }
        if lower == "-contentproc" {
            return "Content";
        }
    }
    "Browser"
}

/// Role plus utility subtype / extension so Task Manager-style labels work.
#[must_use]
pub fn process_caption(command: &[String]) -> String {
    if has_flag(command, "--extension-process") {
        return "Extension Renderer".to_owned();
    }
    let role = process_role(command);
    if let Some(subtype) = utility_subtype(command) {
        return format!("Utility: {subtype}");
    }
    match role {
        "GPU" => "GPU Process".to_owned(),
        _ => role.to_owned(),
    }
}

fn has_flag(command: &[String], flag: &str) -> bool {
    command.iter().any(|part| part.eq_ignore_ascii_case(flag))
}

fn utility_subtype(command: &[String]) -> Option<String> {
    command.iter().find_map(|part| {
        let (key, value) = part.split_once('=')?;
        key.eq_ignore_ascii_case("--utility-sub-type")
            .then(|| friendly_utility(value))
    })
}

fn friendly_utility(raw: &str) -> String {
    let known = match raw.to_ascii_lowercase().as_str() {
        "network.mojom.networkservice" => "Network Service",
        "storage.mojom.storageservice" => "Storage Service",
        "audio.mojom.audioservice" => "Audio Service",
        "video_capture.mojom.videocaptureservice" => "Video Capture",
        "edge_search_indexer.mojom.searchindexerinterfacebroker" => "Search Indexer",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_owned();
    }
    let last = raw.rsplit(['.', '/']).next().unwrap_or(raw);
    let mut out = String::new();
    let mut previous_was_lower = false;
    for character in last.chars() {
        if character == '_' || character == '-' {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            previous_was_lower = false;
        } else {
            if character.is_uppercase() && previous_was_lower && !out.ends_with(' ') {
                out.push(' ');
            }
            out.push(character);
            previous_was_lower = character.is_lowercase();
        }
    }
    if out.is_empty() { raw.to_owned() } else { out }
}

/// True when stopping this helper does not kill the browser process.
#[must_use]
pub fn can_stop_helper(role: &'static str) -> bool {
    matches!(
        role,
        "Renderer"
            | "Content"
            | "Utility"
            | "Extension"
            | "Dedicated Worker"
            | "Shared Worker"
            | "Service Worker"
            | "Prerender"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_edge_is_browser() {
        assert_eq!(process_role(&["msedge.exe".into()]), "Browser");
        assert!(!can_stop_helper("Browser"));
    }

    #[test]
    fn renderer_is_stoppable() {
        assert_eq!(
            process_role(&["msedge.exe".into(), "--type=renderer".into()]),
            "Renderer"
        );
        assert!(can_stop_helper("Renderer"));
    }

    #[test]
    fn gpu_is_not_stoppable() {
        assert_eq!(
            process_role(&["msedge.exe".into(), "--type=gpu-process".into()]),
            "GPU"
        );
        assert!(!can_stop_helper("GPU"));
    }

    #[test]
    fn utility_caption_uses_a_task_manager_style_subtype() {
        assert_eq!(
            process_caption(&[
                "msedge.exe".into(),
                "--type=utility".into(),
                "--utility-sub-type=network.mojom.NetworkService".into(),
            ]),
            "Utility: Network Service"
        );
        assert_eq!(
            process_caption(&[
                "msedge.exe".into(),
                "--type=utility".into(),
                "--utility-sub-type=video_capture.mojom.VideoCaptureService".into(),
            ]),
            "Utility: Video Capture"
        );
        assert_eq!(
            process_caption(&[
                "msedge.exe".into(),
                "--type=utility".into(),
                "--utility-sub-type=storage.mojom.StorageService".into(),
            ]),
            "Utility: Storage Service"
        );
    }

    #[test]
    fn gpu_and_worker_captions_describe_the_process() {
        assert_eq!(
            process_caption(&["msedge.exe".into(), "--type=gpu-process".into()]),
            "GPU Process"
        );
        assert_eq!(
            process_caption(&["msedge.exe".into(), "--type=dedicated-worker".into()]),
            "Dedicated Worker"
        );
        assert_eq!(
            process_caption(&["msedge.exe".into(), "--type=service-worker".into()]),
            "Service Worker"
        );
        assert!(can_stop_helper("Dedicated Worker"));
        assert!(can_stop_helper("Service Worker"));
    }

    #[test]
    fn extension_renderer_caption() {
        assert_eq!(
            process_caption(&[
                "msedge.exe".into(),
                "--type=renderer".into(),
                "--extension-process".into(),
            ]),
            "Extension Renderer"
        );
    }
}
