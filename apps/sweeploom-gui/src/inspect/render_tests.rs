//! Headless renders: every Overview, Ghost and Disk state paints and says the
//! right sentence. Text is read back from the painted shapes.

use super::tests::{app_with, frame};
use super::{Ghost, InspectTab, Subject, fixtures};
use eframe::egui::{self, Pos2, Rect, Shape, vec2};

fn collect(shape: &Shape, out: &mut String) {
    match shape {
        Shape::Text(text) => {
            out.push_str(text.galley.text());
            out.push('\n');
        }
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, out)),
        _ => {}
    }
}

fn texts(output: &egui::FullOutput) -> String {
    let mut out = String::new();
    for clipped in &output.shapes {
        collect(&clipped.shape, &mut out);
    }
    out
}

/// Paint `add` in a central panel and return every string it drew.
pub(super) fn render(mut add: impl FnMut(&mut egui::Ui)) -> String {
    let ctx = egui::Context::default();
    let mut last = String::new();
    for _ in 0..2 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 800.0))),
            ..egui::RawInput::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| add(ui));
        });
        last = texts(&output);
    }
    last
}

#[test]
fn process_overview_shows_tiles_facts_and_the_footer() {
    let process = fixtures::process(7, "node");
    let mut app = app_with(vec![process.clone()], Vec::new());
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Overview, None);
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, Vec::new());
    let text = texts(&frame(&ctx, &mut app, Vec::new()));
    for expect in [
        "node",
        "pid 7",
        "Memory",
        "CPU",
        "Network",
        "Disk I/O",
        "Executable",
        "Directory",
        "Command",
        "Copy details",
        "Stop process",
        "Dev server",
    ] {
        assert!(text.contains(expect), "missing {expect:?} in {text}");
    }
}

#[test]
fn system_processes_offer_no_stop() {
    let mut process = fixtures::process(4, "System");
    process.safety_class = sweeploom_core::ProcessSafetyClass::SystemService;
    let mut app = app_with(vec![process.clone()], Vec::new());
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Overview, None);
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, Vec::new());
    let text = texts(&frame(&ctx, &mut app, Vec::new()));
    assert!(text.contains("System services stay running."), "{text}");
    assert!(!text.contains("Stop process"), "{text}");
}

#[test]
fn an_exited_process_shows_the_caution_banner() {
    let process = fixtures::process(7, "node");
    let mut app = app_with(vec![process.clone()], Vec::new());
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Overview, None);
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, Vec::new());
    app.snapshot.as_mut().unwrap().processes.clear();
    frame(&ctx, &mut app, Vec::new());
    let text = texts(&frame(&ctx, &mut app, Vec::new()));
    assert!(
        text.contains("Exited") && text.contains("Showing the last sample."),
        "{text}"
    );
    assert!(text.contains("node"), "the header keeps the name: {text}");
}

#[test]
fn a_process_opened_after_it_ended_shows_the_ghost() {
    let mut app = app_with(Vec::new(), Vec::new());
    let ghost = Ghost {
        name: "cargo.exe".to_owned(),
        pid: 30112,
        started: std::time::SystemTime::now() - std::time::Duration::from_secs(3600),
        ended: Some(std::time::SystemTime::now() - std::time::Duration::from_secs(720)),
    };
    app.inspect
        .open_ghost(super::tests::key(30112), ghost, None);
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, Vec::new());
    let text = texts(&frame(&ctx, &mut app, Vec::new()));
    assert!(
        text.contains("cargo.exe") && text.contains("pid 30112"),
        "{text}"
    );
    assert!(text.contains("Ended 12 min ago"), "{text}");
    assert!(
        !text.contains("Stop process"),
        "no Stop for a ghost: {text}"
    );
}

#[test]
fn the_disk_tab_of_a_store_build_says_so() {
    let process = fixtures::process(7, "node");
    let mut app = app_with(vec![process.clone()], Vec::new());
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Disk, None);
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut app, Vec::new());
    }
    let text = texts(&frame(&ctx, &mut app, Vec::new()));
    assert!(text.contains("Open files need the full edition."), "{text}");
    assert!(
        text.contains("Disk I/O counters need the full edition."),
        "{text}"
    );
    assert!(text.contains("Not readable"), "{text}");
}

#[test]
fn the_network_tab_carries_the_open_flow_count() {
    let mut process = fixtures::process(7, "node");
    process.network.remotes = vec!["1.2.3.4:443".to_owned(), "5.6.7.8:443".to_owned()];
    let mut app = app_with(vec![process.clone()], Vec::new());
    app.inspect
        .open(Subject::Process(process.key), InspectTab::Overview, None);
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, Vec::new());
    let text = texts(&frame(&ctx, &mut app, Vec::new()));
    assert!(text.contains("Network") && text.contains('2'), "{text}");
}

#[test]
fn a_session_overview_renders_on_an_app_built_for_tests() {
    let root = fixtures::process(7, "node");
    let helper = fixtures::process(8, "esbuild");
    let session = fixtures::session(5, &[&root, &helper]);
    let mut app = app_with(vec![root, helper], vec![session]);
    app.inspect.open(
        Subject::Session(sweeploom_core::SessionId(5)),
        InspectTab::Overview,
        None,
    );
    let ctx = egui::Context::default();
    frame(&ctx, &mut app, Vec::new());
    let text = texts(&frame(&ctx, &mut app, Vec::new()));
    assert!(text.contains("2 processes"), "{text}");
    assert!(
        text.contains("Scope"),
        "the scope combo shows for two members: {text}"
    );
    assert!(text.contains("Activity"), "{text}");
}
