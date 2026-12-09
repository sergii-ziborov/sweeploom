//! `NtQuerySystemInformation` with a bounded grow loop, plus small handle helpers.

use std::mem::size_of;

use windows_sys::Wdk::System::SystemInformation::NtQuerySystemInformation;
use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, STATUS_BUFFER_TOO_SMALL, STATUS_INFO_LENGTH_MISMATCH,
};
use windows_sys::Win32::System::Threading::OpenProcess;

/// `SystemProcessInformation`.
pub(crate) const CLASS_PROCESSES: i32 = 5;
/// `SystemExtendedHandleInformation`.
pub(crate) const CLASS_HANDLES: i32 = 64;

/// How a class grows: start size, slack added to the reported size, cap.
pub(crate) struct Growth {
    pub(crate) start: usize,
    pub(crate) slack: usize,
    pub(crate) cap: usize,
    pub(crate) tries: usize,
}

pub(crate) const HANDLES: Growth = Growth {
    start: 16 << 20,
    slack: 2 << 20,
    cap: 256 << 20,
    tries: 4,
};

pub(crate) const PROCESSES: Growth = Growth {
    start: 512 << 10,
    slack: 128 << 10,
    cap: 64 << 20,
    tries: 4,
};

/// An 8-aligned buffer holding `len` valid bytes from the kernel.
pub(crate) struct Buf {
    words: Vec<u64>,
    len: usize,
}

impl Buf {
    pub(crate) fn bytes(&self) -> &[u8] {
        let len = self.len.min(self.words.len() * size_of::<u64>());
        // SAFETY: `words` owns at least `len` initialized bytes; `u64` has no
        // padding, so viewing them as `u8` is valid for the borrow's lifetime.
        unsafe { std::slice::from_raw_parts(self.words.as_ptr().cast::<u8>(), len) }
    }
}

/// One snapshot of `class`, or the last NTSTATUS on failure.
pub(crate) fn query(class: i32, growth: &Growth) -> Result<Buf, i32> {
    let mut size = growth.start;
    let mut last = STATUS_INFO_LENGTH_MISMATCH;
    for _ in 0..growth.tries {
        let mut words = vec![0_u64; size.div_ceil(size_of::<u64>())];
        let capacity = u32::try_from(words.len() * size_of::<u64>()).unwrap_or(u32::MAX);
        let mut needed = 0_u32;
        // SAFETY: `words` is writable and 8-aligned for `capacity` bytes, and
        // `needed` is a live u32; the kernel writes nothing past `capacity`.
        let status = unsafe {
            NtQuerySystemInformation(class, words.as_mut_ptr().cast(), capacity, &mut needed)
        };
        if status >= 0 {
            // The buffer was zeroed, so trusting `capacity` when no length came
            // back only adds zero bytes, which parse as "no more entries".
            let len = match needed {
                0 => capacity as usize,
                n => (n as usize).min(capacity as usize),
            };
            return Ok(Buf { words, len });
        }
        last = status;
        if status != STATUS_INFO_LENGTH_MISMATCH && status != STATUS_BUFFER_TOO_SMALL {
            return Err(status);
        }
        let grown = (needed as usize).max(size).saturating_add(growth.slack);
        if grown > growth.cap {
            return Err(status);
        }
        size = grown;
    }
    Err(last)
}

/// Read a little-endian `usize` (pointer-width) at `at`.
pub(crate) fn usize_at(bytes: &[u8], at: usize) -> Option<usize> {
    let raw = bytes.get(at..at.checked_add(size_of::<usize>())?)?;
    let mut word = [0_u8; size_of::<usize>()];
    word.copy_from_slice(raw);
    Some(usize::from_le_bytes(word))
}

pub(crate) fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let raw: [u8; 4] = bytes.get(at..at.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(raw))
}

pub(crate) fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let raw: [u8; 2] = bytes.get(at..at.checked_add(2)?)?.try_into().ok()?;
    Some(u16::from_le_bytes(raw))
}

pub(crate) fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let raw: [u8; 8] = bytes.get(at..at.checked_add(8)?)?.try_into().ok()?;
    Some(u64::from_le_bytes(raw))
}

/// An owned process or token handle, closed on drop.
pub(crate) struct Owned(pub(crate) HANDLE);

// SAFETY: a kernel handle value may be used and closed from any thread.
unsafe impl Send for Owned {}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: `Owned` is only built from a handle this crate opened and
        // nobody else closes; this is its single close.
        unsafe { CloseHandle(self.0) };
    }
}

/// `OpenProcess`, or the Win32 error code.
pub(crate) fn open_process(access: u32, pid: u32) -> Result<Owned, u32> {
    // SAFETY: plain call; a null return means failure and is checked below.
    let handle = unsafe { OpenProcess(access, 0, pid) };
    if handle.is_null() {
        // SAFETY: reads this thread's last error right after the failed call.
        return Err(unsafe { windows_sys::Win32::Foundation::GetLastError() });
    }
    Ok(Owned(handle))
}
