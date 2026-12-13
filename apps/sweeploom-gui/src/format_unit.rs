//! Byte sizes in the convention of the operating system's file manager.
//!
//! Windows Explorer and the SweepLoom CLI count 1 GB as 2^30 bytes, as does
//! Linux file managers. macOS Finder counts 10^9. Every size the GUI shows or
//! parses goes through [`UNIT`], so changing the convention is a one-line edit.

/// How many bytes a KB, MB and GB hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// 1 KB = 1000 bytes (macOS Finder).
    Decimal,
    /// 1 KB = 1024 bytes (Windows Explorer, Linux).
    Binary,
}

/// The convention of the platform this build runs on.
pub const UNIT: Unit = if cfg!(target_os = "macos") {
    Unit::Decimal
} else {
    Unit::Binary
};

impl Unit {
    /// Bytes in one KB.
    #[must_use]
    pub const fn kilo(self) -> u64 {
        match self {
            Self::Decimal => 1_000,
            Self::Binary => 1_024,
        }
    }

    /// Bytes in one MB.
    #[must_use]
    pub const fn mega(self) -> u64 {
        self.kilo() * self.kilo()
    }

    /// Bytes in one GB.
    #[must_use]
    pub const fn giga(self) -> u64 {
        self.mega() * self.kilo()
    }

    /// Bytes in `count` GB, for sizes the user types.
    #[must_use]
    pub fn gigabytes(self, count: f64) -> u64 {
        (count.max(0.0) * self.giga() as f64) as u64
    }
}

/// Human-readable byte count for cards and tables.
#[must_use]
pub fn format_bytes(bytes: u64) -> String {
    format_bytes_in(bytes, UNIT)
}

/// Lower-bound size. Incomplete walks must not look exact.
#[must_use]
pub fn format_bytes_bound(bytes: u64, complete: bool) -> String {
    let text = format_bytes(bytes);
    if complete {
        text
    } else {
        format!("≥ {text}")
    }
}

/// [`format_bytes`] for an explicit convention.
#[must_use]
pub fn format_bytes_in(bytes: u64, unit: Unit) -> String {
    let value = bytes as f64;
    let (gb, mb, kb) = (unit.giga() as f64, unit.mega() as f64, unit.kilo() as f64);
    let tb = gb * kb;
    if value >= tb {
        format!("{:.1} TB", value / tb)
    } else if value >= gb {
        format!("{:.1} GB", value / gb)
    } else if value >= mb {
        format!("{:.1} MB", value / mb)
    } else {
        format!("{} KB", (value / kb).round())
    }
}

/// `n` GB in this platform's convention. Tests use it so one expectation holds on every OS.
#[cfg(test)]
pub(crate) const fn gb(n: u64) -> u64 {
    n * UNIT.giga()
}

/// `n` MB in this platform's convention.
#[cfg(test)]
pub(crate) const fn mb(n: u64) -> u64 {
    n * UNIT.mega()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_and_binary_label_the_same_bytes_differently() {
        assert_eq!(format_bytes_in(1_000_000_000, Unit::Decimal), "1.0 GB");
        assert_eq!(format_bytes_in(1_000_000_000, Unit::Binary), "953.7 MB");
        assert_eq!(format_bytes_in(2_000_000_000, Unit::Binary), "1.9 GB");
        assert_eq!(format_bytes_in(1_073_741_824, Unit::Binary), "1.0 GB");
        assert_eq!(format_bytes_in(1_073_741_824, Unit::Decimal), "1.1 GB");
        assert_eq!(format_bytes_in(2_000_000_000_000, Unit::Decimal), "2.0 TB");
        assert_eq!(format_bytes_in(2_000_000_000_000, Unit::Binary), "1.8 TB");
        assert_eq!(format_bytes_in(999_000_000_000, Unit::Decimal), "999.0 GB");
        assert_eq!(format_bytes_in(5 * 1_048_576, Unit::Binary), "5.0 MB");
        assert_eq!(format_bytes_in(5_000_000, Unit::Decimal), "5.0 MB");
        assert_eq!(format_bytes_in(40 * 1024, Unit::Binary), "40 KB");
        assert_eq!(format_bytes_in(40_000, Unit::Decimal), "40 KB");
        assert_eq!(format_bytes_in(0, Unit::Binary), "0 KB");
    }

    #[test]
    fn the_platform_unit_matches_the_file_manager() {
        if cfg!(target_os = "macos") {
            assert_eq!(UNIT, Unit::Decimal);
        } else {
            assert_eq!(UNIT, Unit::Binary);
        }
        assert_eq!(format_bytes(gb(2)), "2.0 GB");
        assert_eq!(format_bytes(mb(12)), "12.0 MB");
    }

    #[test]
    fn typed_gigabytes_use_the_same_convention_as_the_display() {
        assert_eq!(Unit::Binary.gigabytes(1.0), 1_073_741_824);
        assert_eq!(Unit::Decimal.gigabytes(1.5), 1_500_000_000);
        assert_eq!(Unit::Decimal.gigabytes(-3.0), 0);
        assert_eq!(format_bytes(UNIT.gigabytes(3.0)), "3.0 GB");
    }

    #[test]
    fn a_partial_walk_reads_as_a_lower_bound() {
        assert_eq!(format_bytes_bound(gb(1), true), "1.0 GB");
        assert_eq!(format_bytes_bound(gb(1), false), "≥ 1.0 GB");
    }
}
