//! A PDH query with English counter names (`PdhAddEnglishCounterW`, never localized names).
//!
//! Wildcard counters are read with `PdhGetFormattedCounterArrayW`. Rate counters need two
//! collections, so their first value is `None`. A counter that cannot be added (disabled counters,
//! `PDH_CSTATUS_NO_OBJECT`) is remembered as missing and answers `None` for the whole session.

use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY,
    PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
    PdhGetFormattedCounterArrayW, PdhGetFormattedCounterValue, PdhOpenQueryW,
};

/// Values above 100 % stay as they are (`% Processor Performance` reads 180 % in turbo).
const PDH_FMT_NOCAP100: u32 = 0x8000;
/// `CStatus` values of a usable reading.
const VALID: [u32; 2] = [0, 1];

/// A set of counters read together.
pub struct Query {
    handle: PDH_HQUERY,
    counters: Vec<Option<PDH_HCOUNTER>>,
    collected: u32,
}

/// Index of a counter in its query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counter(usize);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

impl Query {
    /// An empty query. `None` when PDH itself does not open.
    #[must_use]
    pub fn new() -> Option<Self> {
        let mut handle: PDH_HQUERY = std::ptr::null_mut();
        // SAFETY: a null data source means real-time data; `handle` is a valid out pointer.
        let status = unsafe { PdhOpenQueryW(std::ptr::null(), 0, &raw mut handle) };
        (status == 0 && !handle.is_null()).then(|| Self {
            handle,
            counters: Vec::new(),
            collected: 0,
        })
    }

    /// Add a counter by its English path, such as `\Memory\Modified Page List Bytes`.
    pub fn add(&mut self, path: &str) -> Counter {
        let text = wide(path);
        let mut counter: PDH_HCOUNTER = std::ptr::null_mut();
        // SAFETY: the query is open, `text` is NUL-terminated and outlives the call, `counter`
        // is a valid out pointer.
        let status =
            unsafe { PdhAddEnglishCounterW(self.handle, text.as_ptr(), 0, &raw mut counter) };
        self.counters
            .push((status == 0 && !counter.is_null()).then_some(counter));
        Counter(self.counters.len() - 1)
    }

    /// The counter was added.
    #[must_use]
    pub fn has(&self, counter: Counter) -> bool {
        self.counters.get(counter.0).is_some_and(Option::is_some)
    }

    /// How many times `collect` succeeded.
    #[must_use]
    pub fn collections(&self) -> u32 {
        self.collected
    }

    /// Collect every counter now.
    pub fn collect(&mut self) -> bool {
        // SAFETY: the query handle is open until `drop`.
        let ok = unsafe { PdhCollectQueryData(self.handle) } == 0;
        if ok {
            self.collected += 1;
        }
        ok
    }

    /// The value of a single-instance counter.
    #[must_use]
    pub fn value(&self, counter: Counter) -> Option<f64> {
        let handle = (*self.counters.get(counter.0)?)?;
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // SAFETY: `handle` belongs to this open query; `value` is a valid out pointer and the
        // type pointer may be null.
        let status = unsafe {
            PdhGetFormattedCounterValue(
                handle,
                PDH_FMT_DOUBLE | PDH_FMT_NOCAP100,
                std::ptr::null_mut(),
                &raw mut value,
            )
        };
        // SAFETY: PDH_FMT_DOUBLE was asked for, so the union holds a double.
        let number = unsafe { value.Anonymous.doubleValue };
        (status == 0 && VALID.contains(&value.CStatus) && number.is_finite()).then_some(number)
    }

    /// Every instance of a wildcard counter: `(instance name, value)`.
    #[must_use]
    pub fn array(&self, counter: Counter) -> Vec<(String, f64)> {
        let Some(Some(handle)) = self.counters.get(counter.0).copied() else {
            return Vec::new();
        };
        let format = PDH_FMT_DOUBLE | PDH_FMT_NOCAP100;
        let (mut bytes, mut count) = (0_u32, 0_u32);
        // SAFETY: a null buffer with a zero size asks for the size.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                handle,
                format,
                &raw mut bytes,
                &raw mut count,
                std::ptr::null_mut(),
            )
        };
        if status != PDH_MORE_DATA || bytes == 0 {
            return Vec::new();
        }
        let item = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        let slots = (bytes as usize).div_ceil(item) + 1;
        let mut buffer = vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); slots];
        let mut bytes = u32::try_from(slots * item).unwrap_or(u32::MAX);
        // SAFETY: the buffer is `bytes` long and aligned for the items; PDH writes the items
        // first and their names after them, inside the same buffer.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                handle,
                format,
                &raw mut bytes,
                &raw mut count,
                buffer.as_mut_ptr(),
            )
        };
        if status != 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(count as usize);
        for item in buffer.iter().take(count as usize) {
            if !VALID.contains(&item.FmtValue.CStatus) {
                continue;
            }
            // SAFETY: PDH_FMT_DOUBLE was asked for; the name points into `buffer`, which is
            // alive, and is NUL-terminated.
            let (name, value) = unsafe {
                (
                    wide_to_string(item.szName),
                    item.FmtValue.Anonymous.doubleValue,
                )
            };
            if value.is_finite() {
                out.push((name, value));
            }
        }
        out
    }
}

/// Read a NUL-terminated UTF-16 string.
///
/// # Safety
/// `ptr` is null or points to a NUL-terminated UTF-16 string.
pub(crate) unsafe fn wide_to_string(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0;
    // SAFETY: the caller promises a terminating NUL, so every read up to it is in bounds.
    while len < 32_768 && unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: `len` elements were just read.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) })
}

/// A fixed UTF-16 buffer up to its first NUL.
#[must_use]
pub(crate) fn wide_buf(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

impl Drop for Query {
    fn drop(&mut self) {
        // SAFETY: the handle came from PdhOpenQueryW and is closed once.
        unsafe {
            PdhCloseQuery(self.handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_memory_counter_reads_without_admin_and_a_bogus_one_is_missing() {
        let Some(mut query) = Query::new() else {
            return;
        };
        let modified = query.add(r"\Memory\Modified Page List Bytes");
        let bogus = query.add(r"\No Such Object\Nothing");
        assert!(!query.has(bogus));
        assert!(query.collect());
        assert_eq!(query.collections(), 1);
        if query.has(modified) {
            assert!(query.value(modified).is_some_and(|v| v >= 0.0));
        }
        assert_eq!(query.value(bogus), None);
        assert!(query.array(bogus).is_empty());
        assert_eq!(wide_buf(&[72, 105, 0, 33]), "Hi");
    }
}
