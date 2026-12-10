//! PDH GPU instance names, parsed without any OS call.

/// `(pid, engine type)` of a `\GPU Engine(*)` instance such as
/// `pid_1234_luid_0x00000000_0x0000C3F2_phys_0_eng_0_engtype_3D`.
#[must_use]
pub fn gpu_instance(name: &str) -> Option<(u32, String)> {
    let pid = field(name, "pid_")?.parse().ok()?;
    let (_, kind) = name.split_once("_engtype_")?;
    (!kind.is_empty()).then(|| (pid, kind.to_owned()))
}

/// The adapter of any GPU instance: `0x00000000_0x0000C3F2` from `..._luid_0x00000000_0x0000C3F2_phys_0...`.
#[must_use]
pub fn gpu_luid(name: &str) -> Option<String> {
    let rest = name.split_once("luid_")?.1;
    let (high, rest) = rest.split_once('_')?;
    let low = rest.split('_').next()?;
    (high.starts_with("0x") && low.starts_with("0x")).then(|| format!("{high}_{low}"))
}

/// `(pid, luid)` of a `\GPU Process Memory(*)` instance such as `pid_1234_luid_0x0_0x1_phys_0`.
#[must_use]
pub fn gpu_process_instance(name: &str) -> Option<(u32, String)> {
    Some((field(name, "pid_")?.parse().ok()?, gpu_luid(name)?))
}

/// The text after `key` up to the next underscore.
fn field<'a>(name: &'a str, key: &str) -> Option<&'a str> {
    let rest = name
        .strip_prefix(key)
        .or_else(|| name.split_once(&format!("_{key}")).map(|(_, r)| r))?;
    rest.split('_').next().filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGINE: &str = "pid_1234_luid_0x00000000_0x0000C3F2_phys_0_eng_0_engtype_3D";

    #[test]
    fn engine_instances_give_pid_and_type() {
        assert_eq!(gpu_instance(ENGINE), Some((1234, "3D".to_owned())));
        let decode = "pid_77_luid_0x00000000_0x0000C3F2_phys_0_eng_2_engtype_VideoDecode";
        assert_eq!(gpu_instance(decode), Some((77, "VideoDecode".to_owned())));
        assert_eq!(
            gpu_instance("pid_0_luid_0x0_0x1_phys_0_eng_0_engtype_Copy")
                .unwrap()
                .0,
            0
        );
    }

    #[test]
    fn malformed_names_give_none_and_never_panic() {
        for bad in [
            "",
            "pid_",
            "pid_x_engtype_3D",
            "luid_0x1_0x2",
            "pid_5_luid_0x1_0x2_phys_0",
            "engtype_3D",
            "pid_5_engtype_",
        ] {
            assert_eq!(gpu_instance(bad), None, "{bad:?}");
        }
        assert_eq!(gpu_process_instance("pid_x_luid_0x1_0x2_phys_0"), None);
    }

    #[test]
    fn the_adapter_comes_out_of_any_instance() {
        assert_eq!(gpu_luid(ENGINE).as_deref(), Some("0x00000000_0x0000C3F2"));
        assert_eq!(
            gpu_luid("luid_0x00000000_0x0000C3F2_phys_0").as_deref(),
            Some("0x00000000_0x0000C3F2")
        );
        assert_eq!(gpu_luid("luid_nothex_0x1"), None);
        assert_eq!(
            gpu_process_instance("pid_42_luid_0x00000000_0x0000C3F2_phys_0"),
            Some((42, "0x00000000_0x0000C3F2".to_owned()))
        );
    }
}
