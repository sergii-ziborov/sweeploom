//! Debug-only screen tour: `SWEEPLOOM_SHOTS=<dir>` saves every screen as PNG, then quits.
//! Optional `SWEEPLOOM_SHOTS_ONLY=sessions,cleanup`, `SWEEPLOOM_SHOTS_PREFIX=final`,
//! `SWEEPLOOM_SHOTS_THEMES=dark,light,cyber`, `SWEEPLOOM_SHOTS_FAKE=net,disk,watch` (synthetic data)
//! and `SWEEPLOOM_SHOTS_FPS=1` (log frame times).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use eframe::egui::{self, ViewportCommand};

use crate::app::SweepLoomApp;
use crate::prefs::ThemeMode;

#[path = "shots_fake.rs"]
mod fake;
#[path = "shots_list.rs"]
mod list;

use list::{ShotSpec, TourPicks};

const PANE_KEY: &str = "sweeploom-shot-pane";
const HEADER_CAP_KEY: &str = "sweeploom-shot-header-cap";
/// Requested 16:10 window; the OS may keep a larger (zoomed) frame.
const SIZE: egui::Vec2 = egui::vec2(1374.0, 858.75);
/// Marker that scrolls the Sessions detail.
const SCROLL: usize = 99;
/// Marker that scrolls the whole page down (Overview below the fold).
const PAGE: usize = 98;

struct Shot {
    name: String,
    spec: usize,
    theme: ThemeMode,
}

struct Tour {
    dir: PathBuf,
    specs: Vec<ShotSpec>,
    shots: Vec<Shot>,
    index: usize,
    /// Shot whose setup already ran.
    prepared: Option<usize>,
    since: Instant,
    asked: bool,
    theme: ThemeMode,
    size: egui::Vec2,
    picks: TourPicks,
    fake_applied: bool,
}

static TOUR: Mutex<Option<Option<Tour>>> = Mutex::new(None);

fn start(app: &SweepLoomApp) -> Option<Tour> {
    let dir = PathBuf::from(std::env::var_os("SWEEPLOOM_SHOTS")?);
    let _ = std::fs::create_dir_all(&dir);
    let only = std::env::var("SWEEPLOOM_SHOTS_ONLY").unwrap_or_default();
    let prefix = std::env::var("SWEEPLOOM_SHOTS_PREFIX").unwrap_or_else(|_| "shot".into());
    let themes = std::env::var("SWEEPLOOM_SHOTS_THEMES").unwrap_or_else(|_| "dark,light".into());
    let specs = list::table();
    let mut shots = Vec::new();
    for (theme, label) in [
        (ThemeMode::Dark, "dark"),
        (ThemeMode::Light, "light"),
        (ThemeMode::Cyberpunk, "cyber"),
    ] {
        if !themes.split(',').any(|part| part.trim() == label) {
            continue;
        }
        for (spec, item) in specs.iter().enumerate() {
            let wanted =
                only.is_empty() || only.split(',').any(|part| item.name.contains(part.trim()));
            if wanted && (item.store || !crate::edition::STORE) {
                shots.push(Shot {
                    name: format!("{prefix}-{label}-{}", item.name),
                    spec,
                    theme,
                });
            }
        }
    }
    Some(Tour {
        dir,
        specs,
        shots,
        index: 0,
        prepared: None,
        since: Instant::now() + Duration::from_secs(3),
        asked: false,
        theme: app.prefs.theme,
        size: SIZE,
        picks: TourPicks {
            fake: fake::Fake::from_env(),
            ..TourPicks::default()
        },
        fake_applied: false,
    })
}

/// Width in px the header strip is limited to, for the overflow shot.
pub fn header_cap(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|data| data.get_temp::<f32>(egui::Id::new(HEADER_CAP_KEY)))
}

/// Detail scroll offset forced by the tour, if any.
pub fn scroll(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|data| data.get_temp::<usize>(egui::Id::new(PANE_KEY)))
        .filter(|pane| *pane == SCROLL)
        .map(|_| 430.0)
}

/// Page scroll offset forced by the tour, if any.
pub fn page_scroll(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|data| data.get_temp::<usize>(egui::Id::new(PANE_KEY)))
        .filter(|pane| *pane == PAGE)
        .map(|_| 760.0)
}

/// Close the modal, restore the size, then run the shot's setup once.
/// True when the shot cannot be taken and the tour should move on.
fn prepare(tour: &mut Tour, ctx: &egui::Context, app: &mut SweepLoomApp) -> bool {
    let spec = &tour.specs[tour.shots[tour.index].spec];
    app.inspect.close();
    let size = spec.size.unwrap_or(SIZE);
    if size != tour.size {
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(size));
        tour.size = size;
    }
    ctx.data_mut(|data| {
        data.remove::<usize>(egui::Id::new(PANE_KEY));
        data.remove::<f32>(egui::Id::new(HEADER_CAP_KEY));
    });
    tour.picks.skip = false;
    app.nav = spec.nav;
    (spec.setup)(app, ctx, &mut tour.picks);
    tour.prepared = Some(tour.index);
    tour.since = Instant::now();
    tour.asked = false;
    tour.picks.skip
}

/// Advance the tour by one frame. No-op unless `SWEEPLOOM_SHOTS` is set.
pub fn drive(ctx: &egui::Context, app: &mut SweepLoomApp) {
    let mut guard = TOUR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let slot = guard.get_or_insert_with(|| {
        let tour = start(app);
        if tour.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(SIZE));
        }
        tour
    });
    let Some(tour) = slot else {
        return;
    };
    if std::env::var_os("SWEEPLOOM_SHOTS_FPS").is_some() {
        static LAST: Mutex<Option<Instant>> = Mutex::new(None);
        let mut last = LAST
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(at) = last.replace(Instant::now()) {
            eprintln!("frame {:?}", at.elapsed());
        }
    }
    ctx.request_repaint_after(Duration::from_millis(60));

    if tour.index >= tour.shots.len() {
        app.prefs.theme = tour.theme;
        app.force_quit = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
        return;
    }
    if !tour.fake_applied && app.snapshot.is_some() {
        list::seed_net(app, &mut tour.picks, false);
        tour.fake_applied = true;
    }
    if tour.since > Instant::now() {
        return;
    }
    if tour.prepared != Some(tour.index) && prepare(tour, ctx, app) {
        tour.index += 1;
        return;
    }
    let shot = &tour.shots[tour.index];
    let spec = &tour.specs[shot.spec];
    app.nav = spec.nav;
    app.prefs.theme = shot.theme;
    let slow_store = crate::edition::STORE && spec.name.starts_with("cleanup-explorer");
    let settle = if slow_store { 12 } else { spec.settle_s };
    if !tour.asked && tour.since.elapsed() >= Duration::from_secs(settle) {
        if spec.name == "header-overflow-open" && !crate::chrome::overflowing(ctx) {
            eprintln!("shots: {} is not in overflow mode", shot.name);
        }
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::UserData::new(tour.index)));
        tour.asked = true;
    }
    let image = ctx.input(|input| {
        input.raw.events.iter().find_map(|event| match event {
            egui::Event::Screenshot { image, .. } => Some(image.clone()),
            _ => None,
        })
    });
    if let Some(image) = image.filter(|_| tour.asked) {
        save(&tour.dir.join(format!("{}.png", shot.name)), &image);
        tour.index += 1;
        tour.asked = false;
        tour.since = Instant::now();
    }
}

fn save(path: &std::path::Path, image: &egui::ColorImage) {
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    if let Some(buffer) =
        image::RgbaImage::from_raw(image.size[0] as u32, image.size[1] as u32, bytes)
    {
        let _ = buffer.save(path);
    }
}
