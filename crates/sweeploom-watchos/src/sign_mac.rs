//! macOS: `SecStaticCodeCreateWithPath` and `SecStaticCodeCheckValidity` with the default flags.
//! Offline: the static check reads the signature and the sealed resources on disk.

use std::ffi::c_void;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use super::Signature;

type OsStatus = i32;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFURLCreateFromFileSystemRepresentation(
        alloc: *const c_void,
        buffer: *const u8,
        len: isize,
        is_directory: u8,
    ) -> *const c_void;
    fn CFRelease(object: *const c_void);
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecStaticCodeCreateWithPath(
        path: *const c_void,
        flags: u32,
        code: *mut *const c_void,
    ) -> OsStatus;
    fn SecStaticCodeCheckValidity(
        code: *const c_void,
        flags: u32,
        requirement: *const c_void,
    ) -> OsStatus;
}

/// `errSecCSUnsigned`.
const UNSIGNED: OsStatus = -67062;
/// `errSecCSSignatureFailed`, `errSecCSSignatureInvalid`, `errSecCSReqFailed`,
/// `errSecCSBadResource`, `errSecCSResourcesNotSealed`.
const INVALID: [OsStatus; 5] = [-67061, -67045, -67050, -67054, -67052];

/// What a Security status means.
pub(crate) fn signature_of(status: OsStatus) -> Signature {
    match status {
        0 => Signature::Valid,
        UNSIGNED => Signature::Unsigned,
        s if INVALID.contains(&s) => Signature::Invalid,
        _ => Signature::Unknown,
    }
}

/// Check one file or bundle.
pub(crate) fn check(path: &Path) -> Signature {
    let bytes = path.as_os_str().as_bytes();
    let Ok(len) = isize::try_from(bytes.len()) else {
        return Signature::Unknown;
    };
    // SAFETY: `bytes` is valid for `len` bytes; a null allocator means the default one.
    let url = unsafe {
        CFURLCreateFromFileSystemRepresentation(
            std::ptr::null(),
            bytes.as_ptr(),
            len,
            u8::from(path.is_dir()),
        )
    };
    if url.is_null() {
        return Signature::Unknown;
    }
    let mut code = std::ptr::null();
    // SAFETY: `url` is a live CFURL and `code` a valid out pointer.
    let mut status = unsafe { SecStaticCodeCreateWithPath(url, 0, &raw mut code) };
    if status == 0 && !code.is_null() {
        // SAFETY: `code` is the live static code object just created; no requirement.
        status = unsafe { SecStaticCodeCheckValidity(code, 0, std::ptr::null()) };
        // SAFETY: `code` was created above and is released once.
        unsafe { CFRelease(code) };
    }
    // SAFETY: `url` was created above and is released once.
    unsafe { CFRelease(url) };
    signature_of(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_map() {
        assert_eq!(signature_of(0), Signature::Valid);
        assert_eq!(signature_of(UNSIGNED), Signature::Unsigned);
        assert_eq!(signature_of(-67061), Signature::Invalid);
        assert_eq!(signature_of(-1), Signature::Unknown);
    }
}
