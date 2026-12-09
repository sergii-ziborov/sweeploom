//! Why `OpenProcess(PROCESS_DUP_HANDLE)` was denied: protected, elevated or another user.

use std::mem::size_of;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows_sys::Win32::Security::{
    GetLengthSid, GetTokenInformation, IsValidSid, TOKEN_ELEVATION, TOKEN_QUERY, TOKEN_USER,
    TokenElevation, TokenUser,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessInformation, OpenProcessToken,
    PROCESS_PROTECTION_LEVEL_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROTECTION_LEVEL_NONE,
    ProcessProtectionLevelInfo,
};

use crate::Access;
use crate::win_handles::current_pid;
use crate::win_query::{Owned, open_process};

static OUR_SID: OnceLock<Option<Vec<u8>>> = OnceLock::new();

/// Classify a denied `pid`. Every step only queries; nothing is changed.
pub(crate) fn classify(pid: u32) -> Access {
    let Ok(process) = open_process(PROCESS_QUERY_LIMITED_INFORMATION, pid) else {
        return Access::Protected;
    };
    if protected(process.0) {
        return Access::Protected;
    }
    let Some(token) = open_token(process.0) else {
        return if session_of(pid).is_some() && session_of(pid) == session_of(current_pid()) {
            Access::Elevated
        } else {
            Access::OtherUser
        };
    };
    let ours = OUR_SID.get_or_init(|| {
        // SAFETY: the pseudo handle of the current process needs no closing.
        let me = unsafe { GetCurrentProcess() };
        open_token(me).and_then(|token| user_sid(&token))
    });
    let theirs = user_sid(&token);
    if theirs.is_some() && ours.is_some() && theirs != *ours {
        return Access::OtherUser;
    }
    if elevated(&token) {
        return Access::Elevated;
    }
    Access::Other(ERROR_ACCESS_DENIED as i32)
}

fn protected(process: HANDLE) -> bool {
    let mut info = PROCESS_PROTECTION_LEVEL_INFORMATION { ProtectionLevel: 0 };
    // SAFETY: `info` is a live struct of the documented type and its exact size
    // is passed; `process` is a live handle with QUERY_LIMITED access.
    let ok = unsafe {
        GetProcessInformation(
            process,
            ProcessProtectionLevelInfo,
            std::ptr::from_mut(&mut info).cast(),
            size_of::<PROCESS_PROTECTION_LEVEL_INFORMATION>() as u32,
        )
    };
    ok != 0 && info.ProtectionLevel != PROTECTION_LEVEL_NONE
}

fn open_token(process: HANDLE) -> Option<Owned> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `process` is live; `token` is a writable out slot.
    let ok = unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) };
    (ok != 0 && !token.is_null()).then_some(Owned(token))
}

/// The token's user SID as bytes.
fn user_sid(token: &Owned) -> Option<Vec<u8>> {
    let mut need = 0_u32;
    // SAFETY: size probe: null buffer with length 0; `need` is a live out slot.
    unsafe { GetTokenInformation(token.0, TokenUser, std::ptr::null_mut(), 0, &mut need) };
    if need == 0 || need > 64 * 1024 {
        return None;
    }
    // `usize` words keep the buffer aligned for TOKEN_USER and its SID.
    let mut words = vec![0_usize; (need as usize).div_ceil(size_of::<usize>())];
    let len = (words.len() * size_of::<usize>()) as u32;
    // SAFETY: `words` is writable and aligned for `len` bytes.
    let ok = unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            words.as_mut_ptr().cast(),
            len,
            &mut need,
        )
    };
    if ok == 0 || (len as usize) < size_of::<TOKEN_USER>() {
        return None;
    }
    // SAFETY: the call succeeded, so `words` starts with a TOKEN_USER and its
    // SID pointer points inside `words`, which is alive for this whole block.
    unsafe {
        let user = &*words.as_ptr().cast::<TOKEN_USER>();
        let sid = user.User.Sid;
        if sid.is_null() || IsValidSid(sid) == 0 {
            return None;
        }
        let sid_len = GetLengthSid(sid) as usize;
        let start = sid.cast::<u8>().cast_const();
        let base = words.as_ptr().cast::<u8>();
        let end = base.add(len as usize);
        if start < base || start.add(sid_len) > end {
            return None;
        }
        Some(std::slice::from_raw_parts(start, sid_len).to_vec())
    }
}

fn elevated(token: &Owned) -> bool {
    let mut info = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut need = 0_u32;
    // SAFETY: `info` is a live TOKEN_ELEVATION and its exact size is passed.
    let ok = unsafe {
        GetTokenInformation(
            token.0,
            TokenElevation,
            std::ptr::from_mut(&mut info).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut need,
        )
    };
    ok != 0 && info.TokenIsElevated != 0
}

fn session_of(pid: u32) -> Option<u32> {
    let mut session = 0_u32;
    // SAFETY: `session` is a live out slot.
    let ok = unsafe { ProcessIdToSessionId(pid, &mut session) };
    (ok != 0).then_some(session)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_sid_is_readable() {
        // SAFETY: pseudo handle, no close needed.
        let me = unsafe { GetCurrentProcess() };
        let token = open_token(me).expect("own token");
        let sid = user_sid(&token).expect("own sid");
        assert!(sid.len() >= 8);
        assert_eq!(sid[0], 1, "SID revision");
        assert_eq!(sid.len(), 8 + 4 * usize::from(sid[1]));
        assert!(!protected(me));
    }

    #[test]
    fn system_process_is_protected_or_denied() {
        assert_eq!(classify(4), Access::Protected);
    }
}
