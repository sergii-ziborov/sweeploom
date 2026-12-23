//! Read-only NVMe health queries through Realtek RTL9210/RTL9211 USB bridges.
//!
//! The CDB encoding follows smartmontools' `sntrealtek`: vendor opcode `0xe4`, a
//! little-endian transfer length, NVMe Get Log Page (`0x02`), and log id `0x02`.

#[cfg(windows)]
use crate::DiskError;
#[cfg(windows)]
use crate::model_more::NvmeHealth;

const LOG_LEN: usize = 512;
const SENSE_LEN: usize = 32;
#[cfg(any(windows, test))]
const IOCTL_SCSI_PASS_THROUGH_DIRECT: u32 = 0x4d014;

#[cfg(target_pointer_width = "64")]
const DATA_POINTER_OFFSET: usize = 24;
#[cfg(target_pointer_width = "32")]
const DATA_POINTER_OFFSET: usize = 20;
#[cfg(target_pointer_width = "64")]
const SENSE_OFFSET: usize = 32;
#[cfg(target_pointer_width = "32")]
const SENSE_OFFSET: usize = 24;
#[cfg(target_pointer_width = "64")]
const CDB_OFFSET: usize = 36;
#[cfg(target_pointer_width = "32")]
const CDB_OFFSET: usize = 28;
#[cfg(target_pointer_width = "64")]
const HEADER_LEN: usize = 56;
#[cfg(target_pointer_width = "32")]
const HEADER_LEN: usize = 44;

/// Restrict the vendor-specific command to bridges that are known to implement it.
pub(super) fn supports_model(model: &str) -> bool {
    let model = model.to_ascii_lowercase();
    model.contains("rtl9210") || model.contains("rtl9211")
}

fn put(bytes: &mut [u8], at: usize, data: &[u8]) {
    bytes[at..at + data.len()].copy_from_slice(data);
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

#[cfg(test)]
fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

#[cfg(test)]
fn cdb(request: &[u8]) -> &[u8] {
    &request[CDB_OFFSET..CDB_OFFSET + 16]
}

fn log_mut(request: &mut [u8]) -> &mut [u8] {
    let start = HEADER_LEN + SENSE_LEN;
    &mut request[start..start + LOG_LEN]
}

/// Build the native Windows `SCSI_PASS_THROUGH_DIRECT`, sense area and data area.
fn health_request() -> Vec<u8> {
    let mut request = vec![0_u8; HEADER_LEN + SENSE_LEN + LOG_LEN];
    let data_pointer = log_mut(&mut request).as_mut_ptr() as usize;
    put(&mut request, 0, &(HEADER_LEN as u16).to_le_bytes());
    request[6] = 16;
    request[7] = SENSE_LEN as u8;
    request[8] = 1; // SCSI_IOCTL_DATA_IN
    put(&mut request, 12, &(LOG_LEN as u32).to_le_bytes());
    put(&mut request, 16, &5_u32.to_le_bytes());
    put(
        &mut request,
        DATA_POINTER_OFFSET,
        &data_pointer.to_le_bytes(),
    );
    put(
        &mut request,
        SENSE_OFFSET,
        &(HEADER_LEN as u32).to_le_bytes(),
    );
    request[CDB_OFFSET] = 0xe4;
    put(
        &mut request,
        CDB_OFFSET + 1,
        &(LOG_LEN as u16).to_le_bytes(),
    );
    request[CDB_OFFSET + 3] = 0x02;
    request[CDB_OFFSET + 4] = 0x02;
    request
}

/// Reject a zeroed or saturated buffer and implausible mandatory health fields.
fn plausible_log(log: &[u8]) -> bool {
    log.len() == LOG_LEN
        && log.iter().any(|byte| *byte != 0)
        && log.iter().any(|byte| *byte != 0xff)
        && u16_at(log, 1) > 0
        && log[3] <= 100
        && log[4] <= 100
}

/// Read the 512-byte NVMe SMART / health log without sending any write command.
#[cfg(windows)]
pub(super) fn read_health(handle: &super::handle::Handle) -> Result<NvmeHealth, DiskError> {
    use super::handle::map_error;
    let mut request = health_request();
    handle
        .control_in_place(IOCTL_SCSI_PASS_THROUGH_DIRECT, &mut request)
        .map_err(map_error)?;
    if request[2] != 0 {
        return Err(DiskError::Io(format!(
            "The Realtek bridge returned SCSI status 0x{:02x}.",
            request[2]
        )));
    }
    let log = log_mut(&mut request);
    if !plausible_log(log) {
        return Err(DiskError::Unsupported(
            "the Realtek bridge returned no plausible NVMe health log",
        ));
    }
    super::health::parse_nvme_log(log)
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_known_realtek_bridge_models_get_the_vendor_command() {
        assert!(super::supports_model("Realtek RTL9210C"));
        assert!(super::supports_model("RTL9211B-CG NVMe USB"));
        assert!(!super::supports_model("Realtek RTL9220DP"));
        assert!(!super::supports_model("USB SSD"));
        assert!(!super::supports_model("ASMedia ASM2362"));
    }

    #[test]
    fn the_health_request_has_the_windows_layout_and_smartmontools_cdb() {
        let mut request = super::health_request();
        let cdb = super::cdb(&request);
        assert_eq!(cdb[0], 0xe4);
        assert_eq!(&cdb[1..3], &512_u16.to_le_bytes());
        assert_eq!(cdb[3], 0x02, "NVMe Get Log Page");
        assert_eq!(cdb[4], 0x02, "SMART / health log");
        assert!(cdb[5..].iter().all(|byte| *byte == 0));
        assert_eq!(super::u16_at(&request, 0), super::HEADER_LEN as u16);
        assert_eq!(request[6], 16);
        assert_eq!(request[7], super::SENSE_LEN as u8);
        assert_eq!(request[8], 1, "data from device");
        assert_eq!(super::u32_at(&request, 12), 512);
        assert_eq!(super::u32_at(&request, 16), 5);
        assert_eq!(
            super::u32_at(&request, super::SENSE_OFFSET),
            super::HEADER_LEN as u32
        );
        assert_eq!(super::IOCTL_SCSI_PASS_THROUGH_DIRECT, 0x4d014);
        assert_eq!(request.len(), super::HEADER_LEN + super::SENSE_LEN + 512);
        let data = super::log_mut(&mut request);
        data[0] = 0x5a;
        assert_eq!(request[super::HEADER_LEN + super::SENSE_LEN], 0x5a);
    }

    #[test]
    fn empty_and_ff_filled_replies_are_not_accepted_as_health() {
        assert!(!super::plausible_log(&[0_u8; 512]));
        assert!(!super::plausible_log(&[0xff_u8; 512]));
        let mut log = [0_u8; 512];
        log[1..3].copy_from_slice(&313_u16.to_le_bytes());
        assert!(super::plausible_log(&log));
    }
}
