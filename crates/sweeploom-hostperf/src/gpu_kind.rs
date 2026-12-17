//! What kind of device a GPU adapter is, which memory pool counts, short names, driver dates and
//! problem texts. Pure code: no OS call, so every platform compiles and tests it.

use crate::{AdapterKind, GpuAdapter, GpuIssue, MemPool, MemUse};

/// Bits of `D3DKMT_ADAPTERTYPE` (`KMTQAITYPE_ADAPTERTYPE`).
pub mod bits {
    /// Can render.
    pub const RENDER: u32 = 1 << 0;
    /// Can drive a display.
    pub const DISPLAY: u32 = 1 << 1;
    /// A software device.
    pub const SOFTWARE: u32 = 1 << 2;
    /// The discrete half of a hybrid pair.
    pub const HYBRID_DISCRETE: u32 = 1 << 4;
    /// The integrated half of a hybrid pair.
    pub const HYBRID_INTEGRATED: u32 = 1 << 5;
    /// Compute only: no graphics (an NPU, or a compute card).
    pub const COMPUTE_ONLY: u32 = 1 << 11;
}

const MIB: u64 = 1 << 20;
/// A card with at least this much memory of its own counts as discrete when the bits do not say.
const DISCRETE_MIN: u64 = 512 * MIB;
/// A driver older than this many days is worth a note.
pub const OLD_DRIVER_DAYS: u64 = 730;

/// The kind of an adapter. `type_bits` come from the kernel (none when it could not be asked),
/// the sizes from the kernel or the registry, `engine_kinds` are the engine types seen on it, and
/// `accelerator_class` says Plug and Play files it under compute accelerators.
#[must_use]
pub fn classify(
    type_bits: Option<u32>,
    dedicated_total: Option<u64>,
    shared_total: Option<u64>,
    engine_kinds: &[&str],
    accelerator_class: bool,
) -> AdapterKind {
    let neural = !engine_kinds.is_empty() && engine_kinds.iter().all(|k| *k == "Neural");
    if let Some(b) = type_bits {
        if b & bits::SOFTWARE != 0 {
            return AdapterKind::Software;
        }
        if b & bits::COMPUTE_ONLY != 0 {
            let npu = accelerator_class || engine_kinds.contains(&"Neural");
            return if npu {
                AdapterKind::Npu
            } else {
                AdapterKind::Discrete
            };
        }
        if b & bits::HYBRID_INTEGRATED != 0 {
            return AdapterKind::Integrated;
        }
        if b & bits::HYBRID_DISCRETE != 0 {
            return AdapterKind::Discrete;
        }
    }
    if neural {
        return AdapterKind::Npu;
    }
    if dedicated_total.is_some_and(|d| d >= DISCRETE_MIN) {
        AdapterKind::Discrete
    } else if shared_total.is_some_and(|s| s > 0) {
        AdapterKind::Integrated
    } else {
        AdapterKind::Unknown
    }
}

impl GpuAdapter {
    /// The memory that counts for this adapter. An integrated GPU and an NPU use system memory
    /// (the dedicated slice is only what was set aside at boot); a card uses its own.
    #[must_use]
    pub fn memory(&self) -> MemUse {
        let shared = MemUse {
            used: self.shared_used,
            total: self.shared_total,
            pool: MemPool::Shared,
            reserved: None,
        };
        match self.kind {
            AdapterKind::Integrated | AdapterKind::Npu => MemUse {
                reserved: self.dedicated_total,
                ..shared
            },
            _ if self.dedicated_total.is_some_and(|t| t > 0) => MemUse {
                used: self.dedicated_used,
                total: self.dedicated_total,
                pool: MemPool::Dedicated,
                reserved: None,
            },
            _ => shared,
        }
    }

    /// A short name for tiles: no `(R)` or `(TM)`, no "NVIDIA GeForce " or "AMD Radeon " in front
    /// of a model, no trailing "Laptop GPU". Without a name: `GPU ...C3F2` (`NPU ...` for an NPU)
    /// from the adapter id.
    #[must_use]
    pub fn short_name(&self) -> String {
        let Some(name) = self
            .name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        else {
            let chars: Vec<char> = self.luid.chars().collect();
            let tail: String = chars[chars.len().saturating_sub(4)..].iter().collect();
            let label = if self.kind == AdapterKind::Npu {
                "NPU"
            } else {
                "GPU"
            };
            return format!("{label} \u{2026}{tail}");
        };
        let mut text = name.to_owned();
        for prefix in ["NVIDIA GeForce ", "AMD Radeon(TM) ", "AMD Radeon "] {
            // Keep "AMD Radeon Graphics": only a model number is worth the shorter form.
            if let Some(rest) = text.strip_prefix(prefix)
                && rest.chars().any(|c| c.is_ascii_digit())
            {
                text = rest.to_owned();
                break;
            }
        }
        for junk in ["(R)", "(TM)", "(r)", "(tm)", "\u{AE}", "\u{2122}"] {
            text = text.replace(junk, "");
        }
        let text = text
            .trim_end_matches(" Laptop GPU")
            .trim_end_matches(" GPU");
        let short = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if short.is_empty() {
            name.to_owned()
        } else {
            short
        }
    }
}

/// `(year, month, day)` from the registry's `DriverDate`, `8-20-2026` (month first); a leading
/// four-digit year (`2026-08-20`) is read too.
#[must_use]
pub fn parse_driver_date(text: &str) -> Option<(u16, u8, u8)> {
    let mut parts = text.trim().split(['-', '/', '.']);
    let (a, b, c) = (parts.next()?, parts.next()?, parts.next()?);
    let num = |s: &str| s.trim().parse::<u32>().ok();
    let (year, month, day) = if a.trim().len() == 4 {
        (num(a)?, num(b)?, num(c)?)
    } else {
        (num(c)?, num(a)?, num(b)?)
    };
    ((1990..=2200).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day))
        .then_some((year as u16, month as u8, day as u8))
}

/// Days from 1970-01-01 to a civil date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Unix seconds of a driver date at midnight UTC.
#[must_use]
pub fn date_unix(date: (u16, u8, u8)) -> u64 {
    let days = days_from_civil(i64::from(date.0), i64::from(date.1), i64::from(date.2));
    u64::try_from(days).unwrap_or(0) * 86_400
}

/// Unix seconds of the `SystemTime='2026-12-01T10:22:33.1234567Z'` attribute of an event's XML.
#[must_use]
pub fn parse_event_time(xml: &str) -> Option<u64> {
    let at = xml.find("SystemTime=")? + "SystemTime=".len();
    let rest = xml.get(at..)?;
    let quote = rest.chars().next().filter(|c| *c == '\'' || *c == '"')?;
    let value = rest.get(1..)?.split(quote).next()?;
    let field = |from: usize, to: usize| value.get(from..to)?.parse::<i64>().ok();
    let (y, mo, d) = (field(0, 4)?, field(5, 7)?, field(8, 10)?);
    let (h, mi, s) = (field(11, 13)?, field(14, 16)?, field(17, 19)?);
    if value.as_bytes().get(10) != Some(&b'T') || !(1..=12).contains(&mo) || !(1..=31).contains(&d)
    {
        return None;
    }
    u64::try_from(days_from_civil(y, mo, d) * 86_400 + h * 3_600 + mi * 60 + s).ok()
}

/// What a Device Manager problem code means, in a few words.
#[must_use]
pub fn problem_text(code: u32) -> String {
    match code {
        10 => "Failed to start".to_owned(),
        22 => "Disabled".to_owned(),
        28 => "No driver".to_owned(),
        31 => "Driver did not load".to_owned(),
        43 => "Stopped by Windows".to_owned(),
        52 => "Unsigned driver".to_owned(),
        other => format!("code {other}"),
    }
}

/// Problems that follow from one reading: a problem code, memory 90 % full or more, an old
/// driver. Resets and "Basic Render only" come from other sources.
#[must_use]
pub fn device_issues(a: &GpuAdapter, problem: Option<u32>, now_unix: u64) -> Vec<GpuIssue> {
    let mut out = Vec::new();
    if let Some(code) = problem.filter(|c| *c > 0) {
        out.push(GpuIssue::Problem { code });
    }
    let mem = a.memory();
    if let (Some(used), Some(total)) = (mem.used, mem.total)
        && total > 0
        && u128::from(used) * 10 >= u128::from(total) * 9
    {
        out.push(GpuIssue::MemoryNearlyFull { used, total });
    }
    if let Some(date) = a.driver.date {
        let age = now_unix.saturating_sub(date_unix(date)) / 86_400;
        if age > OLD_DRIVER_DAYS {
            out.push(GpuIssue::OldDriver {
                age_days: u32::try_from(age).unwrap_or(u32::MAX),
            });
        }
    }
    out
}

#[cfg(test)]
#[path = "gpu_kind_tests.rs"]
mod tests;
