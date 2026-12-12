//! Rules-tab settings of the Watch 2 rules, under the selected rule's text (at most six rows).
//! Edits go to a copy; the engine's settings change (and get saved) only when something changed.

use eframe::egui::{self, RichText};

use crate::theme::{self, Tone};
use crate::watch::Watch;
use crate::watch::activity::Cmd;
use crate::watch::activity::{Floors, Sensitivity, Settings, shown};

fn floors(ui: &mut egui::Ui, f: &mut Floors) {
    let rows: [(&str, &mut f32, f32); 7] = [
        ("CPU, % of a core", &mut f.cpu, 400.0),
        ("Disk read, MB/s", &mut f.read, 2_000.0),
        ("Disk write, MB/s", &mut f.write, 2_000.0),
        ("Upload, MB/s", &mut f.up, 1_000.0),
        ("Download, MB/s", &mut f.down, 1_000.0),
        ("New connections per min", &mut f.conns, 1_000.0),
        ("New child processes per min", &mut f.kids, 1_000.0),
    ];
    egui::Grid::new("w2-floors").num_columns(2).show(ui, |ui| {
        for (label, value, max) in rows {
            ui.label(label);
            ui.add(egui::DragValue::new(value).range(0.1..=max).speed(0.5));
            ui.end_row();
        }
    });
}

fn spike(ui: &mut egui::Ui, s: &mut Settings, relearn: &mut bool) {
    ui.horizontal(|ui| {
        ui.label("Sensitivity");
        for (sens, word) in [
            (Sensitivity::Low, "Low"),
            (Sensitivity::Normal, "Normal"),
            (Sensitivity::High, "High"),
        ] {
            ui.selectable_value(&mut s.sensitivity, sens, word);
        }
    });
    ui.horizontal(|ui| {
        ui.menu_button("Floors\u{2026}", |ui| floors(ui, &mut s.floors));
        let text = RichText::new("Relearn all apps").color(theme::tone(ui, Tone::Warn));
        *relearn = ui.button(text).clicked();
    });
}

fn wifi(ui: &mut egui::Ui, s: &mut Settings) {
    ui.horizontal(|ui| {
        ui.label("Alert after");
        ui.add(egui::DragValue::new(&mut s.wifi_drops.0).range(2..=20));
        ui.label("drops in");
        ui.add(egui::DragValue::new(&mut s.wifi_drops.1).range(1..=60));
        ui.label("min");
    });
    ui.checkbox(
        &mut s.wifi_pmf_note,
        "Note networks without frame protection",
    );
    if cfg!(target_os = "linux") {
        ui.checkbox(&mut s.wifi_monitor, "Read frames from an existing monitor interface")
            .on_hover_text("Needs CAP_NET_RAW, which SweepLoom never asks for. SweepLoom never switches an interface into monitor mode.");
    }
    if cfg!(target_os = "macos") {
        ui.checkbox(&mut s.mac_log, "Read Wi-Fi reasons from the system log")
            .on_hover_text("macOS lets only administrator accounts read the system log.");
    }
}

/// Draw the settings of `id`, if it has any.
pub(super) fn draw(ui: &mut egui::Ui, id: &str, watch: &mut Watch) {
    let mut s = watch.activity.settings().clone();
    let mut relearn = false;
    match id {
        "app.spike" => spike(ui, &mut s, &mut relearn),
        "app.trend" => {
            ui.checkbox(&mut s.trend, "Warn early");
            ui.horizontal(|ui| {
                ui.label("Look ahead");
                ui.add(egui::Slider::new(&mut s.horizon_min, 1..=5).suffix(" min"));
            });
        }
        "file.usb_bulk" => {
            ui.horizontal(|ui| {
                ui.label("Read rate that counts");
                ui.add(
                    egui::DragValue::new(&mut s.usb_bulk_mbps)
                        .range(0.5..=500.0)
                        .suffix(" MB/s"),
                );
            });
        }
        "net.wifi_deauth" => wifi(ui, &mut s),
        _ => return,
    }
    if relearn {
        shown(|sh| sh.cmds.push(Cmd::Relearn(None)));
    }
    if s != *watch.activity.settings() {
        *watch.activity.settings_mut() = s;
    }
}
