//! The kernel's graphics adapter list (D3DKMT in gdi32): every adapter id, compute-only devices
//! such as an NPU included, with its type bits, PCI ids and memory segment sizes. Read-only and
//! without admin rights.
//!
//! Every export is resolved at run time. windows-sys links `D3DKMTEnumAdapters3` from an API set
//! that older Windows lacks, and a static import of it would stop the program from loading
//! there; `D3DKMTEnumAdapters2` is the fallback (it lists no compute-only device). gdi32 stays
//! loaded for the life of the process, because the resolved pointers are kept.

use std::collections::HashMap;
use std::mem::{offset_of, size_of, transmute};
use std::sync::OnceLock;

use windows_sys::Wdk::Graphics::Direct3D::{
    D3DKMT_ADAPTERINFO, D3DKMT_ADAPTERTYPE, D3DKMT_CLOSEADAPTER, D3DKMT_ENUMADAPTERS_FILTER,
    D3DKMT_ENUMADAPTERS2, D3DKMT_ENUMADAPTERS3, D3DKMT_QUERY_DEVICE_IDS, D3DKMT_QUERYADAPTERINFO,
    D3DKMT_SEGMENTSIZEINFO, KMTQAITYPE_ADAPTERTYPE, KMTQAITYPE_GETSEGMENTSIZE,
    KMTQAITYPE_PHYSICALADAPTERDEVICEIDS, KMTQUERYADAPTERINFOTYPE,
};
use windows_sys::Win32::Foundation::{LUID, NTSTATUS, STATUS_BUFFER_TOO_SMALL};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};

use super::ffi::wide;
use super::gpu_match::KmtAdapter;

// The layouts of d3dkmthk.h, checked at compile time: a LUID is 8 bytes on a 4-byte boundary,
// the enumeration filter is a 64-bit union, pointers are pointer-sized.
const _: () = {
    assert!(size_of::<LUID>() == 8);
    assert!(size_of::<D3DKMT_ADAPTERINFO>() == 20);
    assert!(offset_of!(D3DKMT_ADAPTERINFO, AdapterLuid) == 4);
    assert!(offset_of!(D3DKMT_ADAPTERINFO, NumOfSources) == 12);
    assert!(offset_of!(D3DKMT_ADAPTERINFO, bPrecisePresentRegionsPreferred) == 16);
    assert!(size_of::<D3DKMT_ADAPTERTYPE>() == 4);
    assert!(size_of::<D3DKMT_SEGMENTSIZEINFO>() == 24);
    assert!(offset_of!(D3DKMT_SEGMENTSIZEINFO, SharedSystemMemorySize) == 16);
    assert!(size_of::<D3DKMT_QUERY_DEVICE_IDS>() == 28);
    assert!(offset_of!(D3DKMT_QUERY_DEVICE_IDS, DeviceIds) == 4);
    assert!(size_of::<D3DKMT_ENUMADAPTERS_FILTER>() == 8);
    assert!(size_of::<KMTQUERYADAPTERINFOTYPE>() == 4);
    assert!(size_of::<D3DKMT_CLOSEADAPTER>() == 4);
    let ptr = size_of::<usize>();
    assert!(size_of::<D3DKMT_ENUMADAPTERS2>() == 2 * ptr);
    assert!(offset_of!(D3DKMT_ENUMADAPTERS2, pAdapters) == ptr);
    assert!(offset_of!(D3DKMT_ENUMADAPTERS3, NumAdapters) == 8);
    assert!(offset_of!(D3DKMT_ENUMADAPTERS3, pAdapters) == 8 + ptr);
    assert!(size_of::<D3DKMT_ENUMADAPTERS3>() == 8 + 2 * ptr);
    assert!(offset_of!(D3DKMT_QUERYADAPTERINFO, Type) == 4);
    assert!(offset_of!(D3DKMT_QUERYADAPTERINFO, pPrivateDriverData) == 8);
    assert!(offset_of!(D3DKMT_QUERYADAPTERINFO, PrivateDriverDataSize) == 8 + ptr);
};

/// `D3DKMT_ENUMADAPTERS_FILTER.IncludeComputeOnly` (bit 0).
const INCLUDE_COMPUTE_ONLY: u64 = 1;
/// More adapters than any machine has; a guard against a runaway count.
const MAX_ADAPTERS: u32 = 64;

/// What `GetProcAddress` returns.
type RawFn = unsafe extern "system" fn() -> isize;
type EnumFn<T> = unsafe extern "system" fn(*mut T) -> NTSTATUS;
type QueryFn = unsafe extern "system" fn(*mut D3DKMT_QUERYADAPTERINFO) -> NTSTATUS;
type CloseFn = unsafe extern "system" fn(*const D3DKMT_CLOSEADAPTER) -> NTSTATUS;

/// The gdi32 exports used here.
struct Api {
    enum3: Option<EnumFn<D3DKMT_ENUMADAPTERS3>>,
    enum2: Option<EnumFn<D3DKMT_ENUMADAPTERS2>>,
    query: QueryFn,
    close: CloseFn,
}

fn load() -> Option<Api> {
    let name = wide("gdi32.dll");
    // SAFETY: `name` is NUL-terminated; only the system folder is searched, so no planted DLL is
    // picked up. The module is never freed (the pointers below live in a static).
    let module = unsafe {
        LoadLibraryExW(
            name.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if module.is_null() {
        return None;
    }
    // SAFETY: `module` is loaded and `symbol` is a NUL-terminated ASCII name.
    let find = |symbol: &[u8]| unsafe { GetProcAddress(module, symbol.as_ptr()) };
    // SAFETY: each pointer is cast to the signature d3dkmthk.h gives that export (one pointer
    // argument, an NTSTATUS result, the system calling convention); function pointers share one
    // size.
    unsafe {
        Some(Api {
            enum3: find(b"D3DKMTEnumAdapters3\0")
                .map(|f| transmute::<RawFn, EnumFn<D3DKMT_ENUMADAPTERS3>>(f)),
            enum2: find(b"D3DKMTEnumAdapters2\0")
                .map(|f| transmute::<RawFn, EnumFn<D3DKMT_ENUMADAPTERS2>>(f)),
            query: transmute::<RawFn, QueryFn>(find(b"D3DKMTQueryAdapterInfo\0")?),
            close: transmute::<RawFn, CloseFn>(find(b"D3DKMTCloseAdapter\0")?),
        })
    }
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(load).as_ref()
}

/// Adapters opened by an enumeration; every handle is closed on drop.
struct Opened {
    api: &'static Api,
    list: Vec<D3DKMT_ADAPTERINFO>,
    len: usize,
}

impl Opened {
    fn adapters(&self) -> &[D3DKMT_ADAPTERINFO] {
        &self.list[..self.len.min(self.list.len())]
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        for info in self.list.iter().filter(|i| i.hAdapter != 0) {
            let close = D3DKMT_CLOSEADAPTER {
                hAdapter: info.hAdapter,
            };
            // SAFETY: the handle was opened by the enumeration and is closed once; unused
            // entries are zero and skipped.
            unsafe { (self.api.close)(&raw const close) };
        }
    }
}

/// One enumeration call: `(status, count)`. With a null list the kernel only reports the count.
fn enum_call(
    api: &Api,
    compute: bool,
    count: u32,
    list: *mut D3DKMT_ADAPTERINFO,
) -> Option<(NTSTATUS, u32)> {
    if compute {
        let f = api.enum3?;
        let mut args = D3DKMT_ENUMADAPTERS3 {
            Filter: D3DKMT_ENUMADAPTERS_FILTER {
                Value: INCLUDE_COMPUTE_ONLY,
            },
            NumAdapters: count,
            pAdapters: list,
        };
        // SAFETY: `args` is a valid D3DKMT_ENUMADAPTERS3; `list` is null or holds `count`
        // writable entries.
        let status = unsafe { f(&raw mut args) };
        Some((status, args.NumAdapters))
    } else {
        let f = api.enum2?;
        let mut args = D3DKMT_ENUMADAPTERS2 {
            NumAdapters: count,
            pAdapters: list,
        };
        // SAFETY: as above, for D3DKMT_ENUMADAPTERS2.
        let status = unsafe { f(&raw mut args) };
        Some((status, args.NumAdapters))
    }
}

/// Open every adapter: first ask for the count, then fill a list that size; when an adapter
/// arrived in between the kernel says the list is too small and the count is asked again.
fn enumerate(api: &'static Api, compute: bool) -> Option<Opened> {
    let (status, mut count) = enum_call(api, compute, 0, std::ptr::null_mut())?;
    if status < 0 {
        return None;
    }
    for _ in 0..4 {
        let count_now = count.min(MAX_ADAPTERS);
        let mut opened = Opened {
            api,
            list: vec![D3DKMT_ADAPTERINFO::default(); count_now as usize],
            len: 0,
        };
        if opened.list.is_empty() {
            return Some(opened);
        }
        let (status, got) = enum_call(api, compute, count_now, opened.list.as_mut_ptr())?;
        if status == STATUS_BUFFER_TOO_SMALL {
            count = got.max(count_now + 1);
            continue;
        }
        if status < 0 {
            return None;
        }
        opened.len = got as usize;
        return Some(opened);
    }
    None
}

/// Plain data the kernel may fill: any bit pattern is a valid value.
trait Plain: Copy + Default {}
impl Plain for D3DKMT_ADAPTERTYPE {}
impl Plain for D3DKMT_SEGMENTSIZEINFO {}
impl Plain for D3DKMT_QUERY_DEVICE_IDS {}

/// `D3DKMTQueryAdapterInfo` into a `T`, starting from `input` (which carries any in-fields).
fn query<T: Plain>(api: &Api, adapter: u32, kind: KMTQUERYADAPTERINFOTYPE, input: T) -> Option<T> {
    let mut out = input;
    let mut args = D3DKMT_QUERYADAPTERINFO {
        hAdapter: adapter,
        Type: kind,
        pPrivateDriverData: (&raw mut out).cast(),
        PrivateDriverDataSize: u32::try_from(size_of::<T>()).ok()?,
    };
    // SAFETY: `adapter` is open; the data pointer is `out`, writable for exactly the size given,
    // and `T` is plain data the kernel may overwrite.
    let status = unsafe { (api.query)(&raw mut args) };
    (status >= 0).then_some(out)
}

/// `0x00000000_0x00010F0B`: the high part, then the low part, as the GPU counters write it.
fn luid_text(luid: LUID) -> String {
    format!(
        "0x{:08X}_0x{:08X}",
        luid.HighPart.cast_unsigned(),
        luid.LowPart
    )
}

fn describe(api: &Api, info: &D3DKMT_ADAPTERINFO) -> KmtAdapter {
    let h = info.hAdapter;
    let type_bits = query(
        api,
        h,
        KMTQAITYPE_ADAPTERTYPE,
        D3DKMT_ADAPTERTYPE::default(),
    )
    // SAFETY: both members of the union are a plain 32-bit value.
    .map(|t| unsafe { t.Anonymous.Value });
    let sizes = query(
        api,
        h,
        KMTQAITYPE_GETSEGMENTSIZE,
        D3DKMT_SEGMENTSIZEINFO::default(),
    );
    // PhysicalAdapterIndex 0 (the default) is the first physical adapter of a linked set.
    let ids = query(
        api,
        h,
        KMTQAITYPE_PHYSICALADAPTERDEVICEIDS,
        D3DKMT_QUERY_DEVICE_IDS::default(),
    )
    .map(|q| q.DeviceIds)
    .filter(|d| d.VendorID != 0);
    KmtAdapter {
        luid: luid_text(info.AdapterLuid),
        type_bits,
        ven: ids.map(|d| d.VendorID),
        dev: ids.map(|d| d.DeviceID),
        subsys: ids.map(|d| ((d.SubSystemID & 0xFFFF) << 16) | (d.SubVendorID & 0xFFFF)),
        dedicated: sizes.map(|s| s.DedicatedVideoMemorySize),
        shared: sizes.map(|s| s.SharedSystemMemorySize),
    }
}

/// Every adapter the kernel lists, compute-only ones included when this Windows can. Adapters in
/// `cached` are not queried again: their facts do not change while the id lives, and asking a
/// sleeping card could wake it. `None` when gdi32 lacks the exports or the list fails.
pub fn adapters(cached: &HashMap<String, KmtAdapter>) -> Option<Vec<KmtAdapter>> {
    let api = api()?;
    let opened = enumerate(api, true).or_else(|| enumerate(api, false))?;
    let out = opened
        .adapters()
        .iter()
        .map(|info| {
            cached
                .get(&luid_text(info.AdapterLuid))
                .cloned()
                .unwrap_or_else(|| describe(api, info))
        })
        .collect();
    drop(opened);
    Some(out)
}
