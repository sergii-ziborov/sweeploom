use super::{Role, RoleKind, process_role};
use crate::tests::proc;

fn role(name: &str, args: &[&str]) -> Role {
    let process = proc(100, None, name, None, args, 1, 0.0);
    process_role(&process).unwrap_or_else(|| panic!("no role for {name} {args:?}"))
}

fn kind(name: &str, args: &[&str]) -> RoleKind {
    role(name, args).kind
}

const EDGE: &str = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";

#[test]
fn edge_roles_come_from_type_and_utility_sub_type() {
    assert_eq!(kind("msedge.exe", &[EDGE]), RoleKind::Browser);
    let gpu = [
        EDGE,
        "--type=gpu-process",
        "--gpu-preferences=UAAAAAAAAAA",
        "/prefetch:2",
    ];
    assert_eq!(kind("msedge.exe", &gpu), RoleKind::Gpu);
    let network = [
        EDGE,
        "--type=utility",
        "--utility-sub-type=network.mojom.NetworkService",
        "--lang=en-US",
        "/prefetch:3",
    ];
    assert_eq!(kind("msedge.exe", &network), RoleKind::Network);
    let storage = [
        EDGE,
        "--type=utility",
        "--utility-sub-type=storage.mojom.StorageService",
    ];
    assert_eq!(kind("msedge.exe", &storage), RoleKind::Storage);
    let audio = [
        EDGE,
        "--type=utility",
        "--utility-sub-type=audio.mojom.AudioService",
    ];
    assert_eq!(kind("msedge.exe", &audio), RoleKind::Audio);
    let video = [
        EDGE,
        "--type=utility",
        "--utility-sub-type=video_capture.mojom.VideoCaptureService",
    ];
    assert_eq!(kind("msedge.exe", &video), RoleKind::Video);
}

#[test]
fn chrome_renderers_extensions_and_crashpad() {
    let chrome = r"C:\Program Files\Google\Chrome\Application\chrome.exe";
    let renderer = [
        chrome,
        "--type=renderer",
        "--string-annotations",
        "--video-capture-use-gpu-memory-buffer",
        "--lang=en-US",
        "--device-scale-factor=1.25",
        "--num-raster-threads=4",
        "--renderer-client-id=7",
        "/prefetch:1",
    ];
    let found = role("chrome.exe", &renderer);
    assert_eq!(found.kind, RoleKind::Renderer);
    assert_eq!(found.text(), "Renderer (site unknown)");
    let extension = [
        chrome,
        "--type=renderer",
        "--extension-process",
        "--renderer-client-id=9",
    ];
    assert_eq!(kind("chrome.exe", &extension), RoleKind::Extension);
    let crashpad = [
        chrome,
        "--type=crashpad-handler",
        "--user-data-dir=C:\\u",
        "/prefetch:4",
    ];
    assert_eq!(kind("chrome.exe", &crashpad), RoleKind::Crashpad);
    let handler = [r"C:\Program Files\Google\Chrome\Application\126.0\chrome_crashpad_handler.exe"];
    assert_eq!(
        kind("chrome_crashpad_handler.exe", &handler),
        RoleKind::Crashpad
    );
}

#[test]
fn unknown_utility_names_itself() {
    let args = [
        EDGE,
        "--type=utility",
        "--utility-sub-type=data_decoder.mojom.DataDecoderService",
    ];
    let found = role("msedge.exe", &args);
    assert_eq!(found.kind, RoleKind::Utility);
    assert_eq!(found.text(), "Utility (data decoder)");
    let bare = [EDGE, "--type=utility"];
    assert_eq!(role("msedge.exe", &bare).text(), "Utility");
}

#[test]
fn brave_opera_and_vivaldi_use_the_same_flags() {
    for (name, exe) in [
        (
            "brave.exe",
            r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe",
        ),
        (
            "opera.exe",
            r"C:\Users\me\AppData\Local\Programs\Opera\opera.exe",
        ),
        (
            "vivaldi.exe",
            r"C:\Users\me\AppData\Local\Vivaldi\Application\vivaldi.exe",
        ),
    ] {
        assert_eq!(kind(name, &[exe]), RoleKind::Browser, "{name}");
        let gpu = [exe, "--type=gpu-process"];
        assert_eq!(kind(name, &gpu), RoleKind::Gpu, "{name}");
        let renderer = [exe, "--type=renderer", "--lang=en-US"];
        assert_eq!(
            role(name, &renderer).text(),
            "Renderer (site unknown)",
            "{name}"
        );
    }
}

#[test]
fn only_an_app_window_names_a_site() {
    let args = [
        EDGE,
        "--profile-directory=Default",
        "--app=https://Mail.Example.com/inbox?x=1",
    ];
    let found = role("msedge.exe", &args);
    assert_eq!(found.text(), "Browser (mail.example.com)");
    let tab = [EDGE, "--type=renderer", "--app=https://example.com/"];
    assert_eq!(role("msedge.exe", &tab).site, None);
}

#[test]
fn electron_apps_have_a_main_process_and_chromium_helpers() {
    let claude = r"C:\Users\me\AppData\Local\AnthropicClaude\app-1.0.0\claude.exe";
    assert_eq!(kind("claude.exe", &[claude]), RoleKind::Main);
    let renderer = [
        claude,
        "--type=renderer",
        "--app-path=C:\\x\\resources\\app.asar",
        "--enable-sandbox",
    ];
    let found = role("claude.exe", &renderer);
    assert_eq!(found.kind, RoleKind::Renderer);
    assert_eq!(found.text(), "Renderer", "an app window is not a site");
    let node = [
        claude,
        "--type=utility",
        "--utility-sub-type=node.mojom.NodeService",
        "--lang=en-US",
    ];
    assert_eq!(role("claude.exe", &node).label(), "Node service");
    assert_eq!(kind("ChatGPT.exe", &["ChatGPT.exe"]), RoleKind::Main);
    assert_eq!(
        kind("slack.exe", &["slack.exe", "--type=gpu-process"]),
        RoleKind::Gpu
    );
    assert_eq!(kind("ms-teams.exe", &["ms-teams.exe"]), RoleKind::Main);
}

#[test]
fn the_claude_code_cli_is_not_claude_desktop() {
    let cli = [
        r"C:\Users\me\.local\bin\claude.exe",
        "/home/me/.local/bin/claude",
        "/usr/local/bin/claude",
        "/Users/me/.claude/local/claude",
    ];
    for path in cli {
        let process = proc(100, None, "claude", None, &[path], 1, 0.0);
        assert_eq!(process_role(&process), None, "{path}");
    }
    let mac = "/Applications/Claude.app/Contents/MacOS/Claude";
    assert_eq!(kind("Claude", &[mac]), RoleKind::Main);
    let store = r"C:\Program Files\WindowsApps\Claude_1.2.3.0_x64__abc\app\Claude.exe";
    assert_eq!(kind("Claude.exe", &[store]), RoleKind::Main);
}

#[test]
fn vs_code_helpers_are_named() {
    let code = r"C:\Users\me\AppData\Local\Programs\Microsoft VS Code\Code.exe";
    assert_eq!(kind("Code.exe", &[code]), RoleKind::Main);
    let window = [
        code,
        "--type=renderer",
        "--vscode-window-config=vscode:abc",
        "--enable-sandbox",
    ];
    assert_eq!(kind("Code.exe", &window), RoleKind::Window);
    let ext = [
        code,
        "--ms-enable-electron-run-as-node",
        "bootstrap-fork",
        "--type=extensionHost",
    ];
    assert_eq!(role("Code.exe", &ext).label(), "Extension host");
    let pty = [
        code,
        "bootstrap-fork",
        "--type=ptyHost",
        "--logsPath",
        "C:\\logs",
    ];
    assert_eq!(role("Code.exe", &pty).label(), "Terminal host");
    let watcher = [code, "bootstrap-fork", "--type=fileWatcher"];
    assert_eq!(role("Code.exe", &watcher).label(), "File watcher");
    let lsp = [
        code,
        r"C:\ext\json-language-features\server\dist\node\jsonServerMain",
        "--node-ipc",
        "--clientProcessId=4242",
    ];
    assert_eq!(role("Code.exe", &lsp).label(), "Language server");
}

#[test]
fn firefox_content_processes_use_the_last_argument() {
    let firefox = r"C:\Program Files\Mozilla Firefox\firefox.exe";
    assert_eq!(kind("firefox.exe", &[firefox]), RoleKind::Browser);
    let line = |last: &'static str| {
        [
            firefox,
            "-contentproc",
            "--channel=4120.0.1234",
            "-parentBuildID",
            "20250101000000",
            "-prefsHandle",
            "1500",
            "-appDir",
            r"C:\Program Files\Mozilla Firefox\browser",
            "4120",
            "{6b0c5b53-0c8a-47c4-bb0f-1d4a8c0d4f6b}",
            last,
        ]
    };
    let tab = role("firefox.exe", &line("tab"));
    assert_eq!(tab.kind, RoleKind::Tab);
    assert_eq!(tab.text(), "Tab content (site unknown)");
    assert_eq!(kind("firefox.exe", &line("gpu")), RoleKind::Gpu);
    assert_eq!(kind("firefox.exe", &line("rdd")), RoleKind::Video);
    assert_eq!(kind("firefox.exe", &line("socket")), RoleKind::Network);
    assert_eq!(kind("firefox.exe", &line("utility")), RoleKind::Utility);
    assert_eq!(kind("firefox.exe", &line("forkserver")), RoleKind::Zygote);
    assert_eq!(
        role("firefox.exe", &line("privilegedabout")).text(),
        "Tab content (about: pages)"
    );
}

#[test]
fn safari_helpers_use_their_names_and_other_programs_have_no_role() {
    assert_eq!(kind("com.apple.WebKit.WebContent", &[]), RoleKind::Tab);
    assert_eq!(kind("com.apple.WebKit.Networking", &[]), RoleKind::Network);
    let node = proc(
        1,
        None,
        "node.exe",
        None,
        &["node.exe", "server.js"],
        1,
        0.0,
    );
    assert_eq!(process_role(&node), None);
    let explorer = proc(2, None, "explorer.exe", None, &["explorer.exe"], 1, 0.0);
    assert_eq!(process_role(&explorer), None);
}
