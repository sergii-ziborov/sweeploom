//! Typing into the captured window with `SendInput`.

use std::mem::size_of;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, SendInput, VK_CONTROL, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT,
    VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, BringWindowToTop, IsIconic, SW_RESTORE,
    SetForegroundWindow, ShowWindow,
};

use crate::os_windows::{foreground_handle, window_is};
use crate::{FillError, FillRequest, Step};

const KEYS_UP_TIMEOUT: Duration = Duration::from_secs(3);
const FOCUS_TIMEOUT: Duration = Duration::from_millis(1500);
const POLL: Duration = Duration::from_millis(20);
const STEP_PAUSE: Duration = Duration::from_millis(10);
const KEY_PAUSE: Duration = Duration::from_millis(40);
const FOCUS_SETTLE: Duration = Duration::from_millis(60);
/// Characters per `SendInput` call; each needs at most four events.
const CHUNK: usize = 16;

/// Type the request into its window, step by step. Blocking: run it on a
/// worker thread. Never types into any window but the requested one.
pub fn fill(request: FillRequest) -> Result<(), FillError> {
    wait_modifiers_up()?;
    focus(&request)?;
    for step in &request.steps {
        ensure_focus(&request)?;
        match step {
            Step::Username => type_text(&request, &request.username)?,
            Step::Password => type_text(&request, &request.password)?,
            Step::Text(text) => type_text(&request, text)?,
            Step::Tab => press(VK_TAB)?,
            Step::Enter => press(VK_RETURN)?,
            Step::Delay(ms) => sleep(Duration::from_millis(u64::from(*ms))),
        }
        sleep(STEP_PAUSE);
    }
    Ok(())
}

/// The captured window must be in front, owned by the same process and, when
/// a title was captured, still show it. A reused handle or another tab fails.
fn ensure_focus(request: &FillRequest) -> Result<(), FillError> {
    if foreground_handle() == request.window && same_window(request) {
        Ok(())
    } else {
        Err(FillError::FocusLost)
    }
}

fn same_window(request: &FillRequest) -> bool {
    window_is(request.window, request.pid, request.title.as_deref())
}

fn wait_modifiers_up() -> Result<(), FillError> {
    let start = Instant::now();
    while modifier_down() {
        if start.elapsed() > KEYS_UP_TIMEOUT {
            return Err(FillError::KeysHeld);
        }
        sleep(POLL);
    }
    Ok(())
}

fn modifier_down() -> bool {
    [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
        .into_iter()
        // SAFETY: plain call with a value argument; negative = key is down.
        .any(|vk| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0)
}

fn focus(request: &FillRequest) -> Result<(), FillError> {
    let window = request.window;
    if !same_window(request) {
        return Err(FillError::FocusLost);
    }
    if foreground_handle() == window {
        return Ok(());
    }
    let hwnd = window as HWND;
    // SAFETY: plain calls with a window handle; stale handles just fail.
    unsafe {
        AllowSetForegroundWindow(ASFW_ANY);
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
        BringWindowToTop(hwnd);
    }
    let start = Instant::now();
    while foreground_handle() != window {
        if start.elapsed() > FOCUS_TIMEOUT {
            return Err(FillError::FocusLost);
        }
        sleep(POLL);
    }
    sleep(FOCUS_SETTLE);
    Ok(())
}

fn press(vk: u16) -> Result<(), FillError> {
    let mut buf = Vec::with_capacity(2);
    push_key(&mut buf, vk, 0, 0);
    flush(&mut buf)?;
    sleep(KEY_PAUSE);
    Ok(())
}

fn type_text(request: &FillRequest, text: &str) -> Result<(), FillError> {
    let mut buf: Vec<INPUT> = Vec::with_capacity(CHUNK * 4);
    let mut in_chunk = 0;
    for ch in text.chars() {
        push_char(&mut buf, ch);
        in_chunk += 1;
        if in_chunk == CHUNK {
            flush(&mut buf)?;
            in_chunk = 0;
            ensure_focus(request)?;
        }
    }
    flush(&mut buf)
}

fn push_char(buf: &mut Vec<INPUT>, ch: char) {
    match ch {
        '\t' => push_key(buf, VK_TAB, 0, 0),
        '\n' => push_key(buf, VK_RETURN, 0, 0),
        '\r' => {}
        _ => {
            let mut units = [0u16; 2];
            for unit in ch.encode_utf16(&mut units) {
                push_key(buf, 0, *unit, KEYEVENTF_UNICODE);
            }
        }
    }
}

/// Append a down and an up event; both carry the same key.
fn push_key(buf: &mut Vec<INPUT>, vk: u16, scan: u16, flags: u32) {
    buf.push(keyboard_input(vk, scan, flags));
    buf.push(keyboard_input(vk, scan, flags | KEYEVENTF_KEYUP));
}

fn keyboard_input(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Send and wipe the buffer, which may hold secret characters.
fn flush(buf: &mut Vec<INPUT>) -> Result<(), FillError> {
    let wanted = buf.len() as u32;
    let sent = if wanted == 0 {
        0
    } else {
        // SAFETY: `buf` holds `wanted` initialised INPUT values and the size
        // argument is the size of one.
        unsafe { SendInput(wanted, buf.as_ptr(), size_of::<INPUT>() as i32) }
    };
    wipe(buf);
    if sent < wanted {
        Err(FillError::Blocked)
    } else {
        Ok(())
    }
}

fn wipe(buf: &mut Vec<INPUT>) {
    for item in buf.iter_mut() {
        // SAFETY: an all-zero INPUT is valid plain data; `item` is a live
        // exclusive reference. Volatile keeps the compiler from skipping it.
        unsafe { std::ptr::write_volatile(item, std::mem::zeroed()) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    buf.clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chars_become_down_up_pairs_with_surrogates() {
        let mut buf = Vec::new();
        push_char(&mut buf, 'a');
        assert_eq!(buf.len(), 2);
        push_char(&mut buf, '\u{1F600}');
        assert_eq!(buf.len(), 6);
        push_char(&mut buf, '\r');
        assert_eq!(buf.len(), 6);
        push_char(&mut buf, '\t');
        // SAFETY: every INPUT here was built as keyboard input.
        let vk = unsafe { buf[6].Anonymous.ki.wVk };
        assert_eq!(vk, VK_TAB);
    }

    #[test]
    fn wipe_zeroes_and_empties() {
        let mut buf = Vec::with_capacity(4);
        push_char(&mut buf, 'x');
        wipe(&mut buf);
        assert!(buf.is_empty());
    }

    #[test]
    fn fill_into_a_missing_window_never_types() {
        // Handle 1 is never the foreground window; focus must fail first.
        let request = FillRequest {
            window: 1,
            pid: 1,
            title: None,
            username: zeroize::Zeroizing::new("u".into()),
            password: zeroize::Zeroizing::new("p".into()),
            steps: vec![Step::Username],
        };
        assert!(matches!(
            fill(request),
            Err(FillError::FocusLost | FillError::KeysHeld)
        ));
    }
}
