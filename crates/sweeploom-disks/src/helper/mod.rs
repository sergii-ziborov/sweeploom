//! The elevated helper entry point. Owner: D2.
//!
//! **Stub.** Until D2 lands, a `--disk-op` launch exits with code 2 and does nothing.

use std::ffi::OsString;

/// The command-line flag that makes this executable act as the helper.
pub const FLAG: &str = "--disk-op";

/// `None` when `args` has no `--disk-op` (the caller continues as the normal GUI), else
/// the exit code of the helper. The stub refuses: exit code 2.
#[must_use]
pub fn run_from_args<I>(args: I) -> Option<i32>
where
    I: IntoIterator<Item = OsString>,
{
    args.into_iter().any(|arg| arg == FLAG).then_some(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_flag_turns_the_program_into_the_helper() {
        let args = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(run_from_args(args(&["app.exe"])), None);
        assert_eq!(run_from_args(args(&["app.exe", "--minimized"])), None);
        assert_eq!(
            run_from_args(args(&["app.exe", "--disk-op", "abc"])),
            Some(2)
        );
    }
}
