//! Catalog text for the first 26 rules (the five of Watch 2 are in catalog_w2.rs). Titles say only what was observed.

use super::{Needs, Rule};
use crate::watch::types::Family;

macro_rules! rule {
    ($name:ident, $id:literal, $family:ident, $needs:ident, $data:literal,
     $title:literal, $why:literal, $false_pos:literal) => {
        pub(super) const $name: Rule = Rule {
            id: $id,
            family: Family::$family,
            title: $title,
            why: $why,
            false_pos: $false_pos,
            data: $data,
            needs: Needs::$needs,
        };
    };
}

rule! { NET_LOLBIN, "net.lolbin", Network, WINDOWS, "Connections",
"A Windows tool that attackers reuse connected to the internet",
"mshta, certutil, rundll32 and their kind ship with Windows. Attackers use them to fetch and run code because they are trusted.",
"PowerShell is used by installers, winget and scripts every day; it stays Low unless the command line looks dangerous." }
rule! { NET_RAW_IP, "net.raw_ip", Network, FULL, "Connections",
"Unnamed address on an unusual port",
"A program kept talking to an address that has no name, on a port that common services do not use.",
"Many cloud servers have no reverse name. Games, voice chat and some business apps use raw addresses." }
rule! { NET_BEACON, "net.beacon", Network, FULL, "Connections",
"Repeated short connections at a steady rhythm",
"Malware often checks in with its operator on a timer. Watch catches beacons whose connection lasts at least one sample.",
"Update checks, telemetry and sync clients also poll on a timer." }
rule! { NET_FANOUT, "net.fanout", Network, FULL, "Connections",
"One program reached many addresses",
"Reaching many hosts quickly, or many machines on the local network on admin ports, is how scanners and worms spread.",
"Download managers, peer-to-peer apps and network tools reach many hosts." }
rule! { NET_LISTEN_ANY, "net.listen_any", Network, FULL, "Connections",
"A new program listens for connections from other machines",
"A program from Temp or Downloads that accepts connections from the network can be a backdoor.",
"Dev servers, game hosts, container ports and remote-support tools listen on purpose." }
rule! { NET_ODD_PORT, "net.odd_port", Network, FULL, "Connections",
"Connection to a port often used by attack tools",
"Ports such as 4444 and 1337 are defaults of attack frameworks; 9001 and 9030 are Tor relays; 3333 and 14444 are mining pools.",
"Some games, test servers and Tor itself use these ports." }
rule! { NET_UPLOAD, "net.upload", Network, ADMIN, "Traffic sizes (admin)",
"Large upload to one destination",
"Sending far more than it receives to one place is what data theft looks like on the wire.",
"Backups, cloud sync, video calls and pushing to git or a registry upload a lot." }
rule! { NET_TUNNEL, "net.tunnel", Network, FULL, "Command line",
"A tunnel to the internet is running",
"Tunnels such as ngrok, cloudflared, chisel or ssh -R expose this machine to the internet or hide traffic.",
"Developers use ngrok and cloudflared to share a dev server." }
rule! { NET_PROXY, "net.proxy", Network, WINDOWS, "Startup and registry",
"Proxy settings changed",
"Malware sets a proxy to read or change your web traffic.",
"Company networks, VPN clients and some security tools set a proxy or PAC file." }
rule! { APP_MASQUERADE, "app.masquerade", Apps, FULL, "Live sample",
"A program uses a well-known name from the wrong folder",
"Malware names itself svchost.exe or chrome.exe to blend in, but it cannot live in the real program's folder.",
"Portable copies of an app run from elsewhere." }
rule! { APP_CHILD_SHELL, "app.child_shell", Apps, FULL, "Live sample",
"A document app or browser started a command shell",
"Malicious documents and pages start cmd or PowerShell to download the next stage. Short-lived children are usually missed.",
"Some add-ins and admin macros run shell commands." }
rule! { APP_CMDLINE, "app.cmdline", Apps, FULL, "Command line",
"A command line that downloads and runs code, or hides itself",
"Download-and-run, encoded and hidden PowerShell are how ClickFix and fileless attacks start.",
"Installers such as scoop or uv use download-and-run from a terminal; IDEs run hidden PowerShell." }
rule! { APP_TEMP_EXE, "app.temp_exe", Apps, FULL, "Live sample",
"A program runs from Temp or Downloads",
"Installed programs live in Program Files. Malware often runs from Temp or Downloads.",
"Portable tools and some updaters run from Downloads or Temp." }
rule! { APP_HIDDEN_HOG, "app.hidden_hog", Apps, FULL, "Live sample",
"A program from an odd folder kept a CPU core busy",
"Hidden crypto miners run from Temp or AppData and keep a core busy for hours.",
"Some background services and encoders work hard for a long time." }
rule! { APP_BROWSER_DEBUG, "app.browser_debug", Apps, FULL, "Command line",
"A browser with your profile was opened for remote control",
"Remote debugging on your real profile lets another program read cookies and sessions.",
"Test tools such as Playwright use a temporary profile, which is not a finding." }
rule! { APP_REMOTE_ACCESS, "app.remote_access", Apps, FULL, "Live sample",
"A remote-control tool is running",
"Support scams install AnyDesk or similar tools to control the machine.",
"IT departments install remote-support tools on purpose." }
rule! { APP_EXE_GONE, "app.exe_gone", Apps, FULL, "Live sample",
"A running program's file was deleted",
"Malware deletes its own file after starting so it is harder to find.",
"An update replaced the program while it was running." }
rule! { FILE_BROWSER_SECRETS, "file.browser_secrets", Files, FULL, "Open files",
"A program had a browser's saved-login or cookie database open",
"The database is encrypted, but a program reading it is how info-stealers start.",
"Backup tools copy every file, including browser databases." }
rule! { FILE_SSH_KEYS, "file.ssh_keys", Files, FULL, "Open files",
"A program had an SSH private key open",
"A private key lets anyone log in to your servers as you.",
"SSH clients, git and password-manager SSH agents read keys." }
rule! { FILE_CLOUD_CREDS, "file.cloud_creds", Files, FULL, "Open files",
"A program had cloud or registry credentials open",
"These files hold keys to cloud accounts, clusters and package registries.",
"Your own scripts and the matching command-line tools read them." }
rule! { FILE_PASSWORD_DB, "file.password_db", Files, FULL, "Open files",
"A program had a password database open",
"Password databases hold every other password.",
"Password managers and sync tools open them." }
rule! { FILE_WALLET, "file.wallet", Files, FULL, "Open files",
"A program had a crypto wallet open",
"Wallet files and wallet extensions are a top target of info-stealers.",
"Wallet apps, and browsers for their own extensions." }
rule! { FILE_INSTALL_SCRIPT, "file.install_script", Files, FULL, "Open files",
"A package install script had secrets open",
"Supply-chain attacks hide in package install scripts that read keys and tokens. VS Code extensions run inside Code and cannot be told apart from it.",
"Ordinary package installs do not open these files." }
rule! { FILE_MASS_WRITE, "file.mass_write", Files, FULL, "Open files",
"Many documents rewritten quickly",
"Ransomware rewrites many documents in a short time. Detection takes minutes.",
"Sync, photo and archive tools write many files on purpose." }
rule! { FILE_AUTOSTART, "file.autostart", Files, FULL, "Startup and registry",
"A new program starts when you sign in",
"Malware adds itself to the Startup folder or the Run key to survive a restart.",
"Installers add login items for their apps." }
rule! { FILE_HOSTS, "file.hosts", Files, FULL, "Startup and registry",
"The hosts file changed",
"Changing the hosts file can send you to a fake site for a real name.",
"Ad blockers and dev tools add hosts entries." }
