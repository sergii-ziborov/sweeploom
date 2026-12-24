//! Short, offline explanations for common Windows services.

/// Explain a familiar Windows service in plain language.
#[must_use]
pub fn service_explanation(name: &str) -> Option<&'static str> {
    let text = if name.eq_ignore_ascii_case("Dnscache") {
        "Resolves DNS names and keeps a local cache of recent answers so applications do not repeat every lookup."
    } else if name.eq_ignore_ascii_case("BITS") {
        "Transfers files in the background, using spare bandwidth and resuming interrupted downloads. Windows Update and other system components use it."
    } else if name.eq_ignore_ascii_case("WSearch") {
        "Indexes files, email and other content so Start-menu and application searches can return results quickly."
    } else if name.eq_ignore_ascii_case("SysMain") {
        "Analyzes application use and preloads frequently used data into memory to reduce application launch time."
    } else if name.eq_ignore_ascii_case("Schedule") {
        "Runs scheduled tasks at configured times or in response to system events, including maintenance and sign-in tasks."
    } else if name.eq_ignore_ascii_case("Spooler") {
        "Queues print jobs and sends them to local or network printers. Stopping it makes printing unavailable."
    } else if name.eq_ignore_ascii_case("WinDefend") {
        "Provides Microsoft Defender antivirus protection, real-time scanning and threat remediation."
    } else if name.eq_ignore_ascii_case("wuauserv") {
        "Finds, downloads and installs Windows updates through Windows Update."
    } else if name.eq_ignore_ascii_case("EventLog") {
        "Records event messages from Windows, drivers and applications for diagnostics in Event Viewer."
    } else if name.eq_ignore_ascii_case("LanmanServer") {
        "Shares local files, printers and named pipes with other computers over the network."
    } else if name.eq_ignore_ascii_case("LanmanWorkstation") {
        "Connects this computer to shared files, printers and other resources on remote SMB servers."
    } else if name.eq_ignore_ascii_case("W32Time") {
        "Synchronizes the system clock with a time source and provides time synchronization to other computers when configured."
    } else {
        return None;
    };
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_are_local_and_only_for_known_services() {
        assert!(service_explanation("Dnscache").unwrap().contains("DNS"));
        assert!(service_explanation("bits").unwrap().contains("background"));
        assert!(service_explanation("DefinitelyUnknownService").is_none());
    }
}
