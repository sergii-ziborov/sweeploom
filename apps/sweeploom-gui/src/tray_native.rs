//! The Windows and macOS tray backend: the icon, its event bridge and the menu attachment.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use tray_icon::menu::MenuEvent;
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use super::menu::{self as tray_menu, Built, MenuShape};
use super::{Click, TipCache, TrayCommand, classify, is_supported};
use crate::prefs::TrayStyle;
use crate::tray_panel::{PxPos, PxRect};

struct Bridge {
    commands: Mutex<VecDeque<TrayCommand>>,
    wake: OnceLock<eframe::egui::Context>,
    /// The last click on the icon, for the re-open guard.
    click: Mutex<Option<(PxRect, PxPos)>>,
    panel_style: AtomicBool,
}

fn bridge() -> &'static Bridge {
    static BRIDGE: OnceLock<Bridge> = OnceLock::new();
    BRIDGE.get_or_init(|| Bridge {
        commands: Mutex::new(VecDeque::new()),
        wake: OnceLock::new(),
        click: Mutex::new(None),
        panel_style: AtomicBool::new(cfg!(windows)),
    })
}

fn push(command: TrayCommand) {
    if let Ok(mut queue) = bridge().commands.lock() {
        queue.push_back(command);
    }
    if let Some(ctx) = bridge().wake.get() {
        ctx.request_repaint();
    }
}

/// Keeps the tray icon and its menu alive.
pub struct TrayIconHandle {
    icon: TrayIcon,
    menu: Option<(MenuShape, Built)>,
    tip: RefCell<TipCache>,
}

/// Build a tray icon without a menu; `sync_menu` attaches one. `None` when the OS refuses it.
pub fn create() -> Option<TrayIconHandle> {
    if !is_supported() {
        return None;
    }
    let (rgba, width, height) = crate::mark::rgba(32);
    let icon = Icon::from_rgba(rgba, width, height).ok()?;
    let tray = TrayIconBuilder::new()
        .with_tooltip("SweepLoom")
        .with_icon(icon)
        .with_menu_on_left_click(false)
        .build()
        .ok()?;
    Some(TrayIconHandle {
        icon: tray,
        menu: None,
        tip: RefCell::new(TipCache::default()),
    })
}

/// Drain one pending tray command on the GUI thread.
pub fn poll() -> Option<TrayCommand> {
    bridge().commands.lock().ok()?.pop_front()
}

/// The last click on the icon: its rectangle and the pointer, in physical pixels.
pub fn last_click() -> Option<(PxRect, PxPos)> {
    *bridge().click.lock().ok()?
}

/// Make the icon match the style: no menu for the panel, the classic menu otherwise. The
/// menu is rebuilt only when its shape changed.
pub fn sync_menu(tray: &mut TrayIconHandle, style: TrayStyle, shape: &MenuShape) {
    let panel = cfg!(windows) && style == TrayStyle::Panel;
    bridge().panel_style.store(panel, Ordering::Relaxed);
    if panel {
        if tray.menu.take().is_some() {
            tray.icon.set_menu(None);
        }
        return;
    }
    if tray.menu.as_ref().is_some_and(|(have, _)| have == shape) {
        return;
    }
    if let Some(built) = tray_menu::build(&tray_menu::plan(shape)) {
        tray.icon.set_menu(Some(Box::new(built.menu())));
        tray.menu = Some((shape.clone(), built));
    }
}

/// Menu-bar text on macOS: CPU share and RAM in use. Other systems have no such text.
pub fn set_meter(tray: &TrayIconHandle, title: &str) {
    tray.icon.set_title(Some(title));
}

/// Hover text for the icon. Written only when it changed.
pub fn set_tooltip(tray: &TrayIconHandle, text: &str) {
    if tray.tip.borrow_mut().changed(text) {
        let _ = tray.icon.set_tooltip(Some(text));
    }
}

fn rect_of(rect: &tray_icon::Rect) -> PxRect {
    PxRect {
        x: rect.position.x.round() as i32,
        y: rect.position.y.round() as i32,
        w: rect.size.width as i32,
        h: rect.size.height as i32,
    }
}

fn on_event(event: &TrayIconEvent) {
    let (left, released, double, rect, at) = match event {
        TrayIconEvent::Click {
            button,
            button_state,
            rect,
            position,
            ..
        } => (
            *button == MouseButton::Left,
            *button_state == MouseButtonState::Up,
            false,
            rect,
            position,
        ),
        TrayIconEvent::DoubleClick {
            button,
            rect,
            position,
            ..
        } => (*button == MouseButton::Left, false, true, rect, position),
        _ => return,
    };
    let icon = rect_of(rect);
    let cursor = PxPos {
        x: at.x.round() as i32,
        y: at.y.round() as i32,
    };
    if let Ok(mut last) = bridge().click.lock() {
        *last = Some((icon, cursor));
    }
    let panel = bridge().panel_style.load(Ordering::Relaxed);
    match classify(left, released, double, panel) {
        Some(Click::Toggle) => push(TrayCommand::Toggle),
        Some(Click::Panel) => push(TrayCommand::Panel { icon, cursor }),
        None => {}
    }
}

/// Forward tray/menu clicks into the GUI event loop.
pub fn install_wake(ctx: eframe::egui::Context) {
    let _ = bridge().wake.set(ctx);
    TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| on_event(&event)));
    MenuEvent::set_event_handler(Some(|event: MenuEvent| {
        if let Some(command) = tray_menu::command_from_id(event.id().as_ref()) {
            push(command);
        }
    }));
}
