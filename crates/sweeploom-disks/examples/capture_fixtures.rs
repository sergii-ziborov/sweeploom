//! Dumps the raw replies of the access-0 storage queries of one physical drive into a folder,
//! to build parser fixtures. Read-only: the drive is opened with access 0 and only query
//! controls are sent. `cargo run -p sweeploom-disks --example capture_fixtures -- <folder> [disk]`.

#[cfg(windows)]
fn main() {
    use std::path::PathBuf;
    use sweeploom_disks::win::device::{path_of, prop, query};
    use sweeploom_disks::win::handle::{Handle, code, ioctl};
    use sweeploom_disks::win::health::nvme_query;

    let mut args = std::env::args_os().skip(1);
    let Some(folder) = args.next().map(PathBuf::from) else {
        eprintln!("usage: capture_fixtures <folder> [disk number]");
        std::process::exit(2);
    };
    let number: u32 = args
        .next()
        .and_then(|text| text.to_string_lossy().parse().ok())
        .unwrap_or(0);
    std::fs::create_dir_all(&folder).expect("create the folder");
    let handle = Handle::open_query(&path_of(number)).expect("open the drive with access 0");
    let property =
        |id: u32, size: usize| ioctl(&handle, code::STORAGE_QUERY_PROPERTY, &query(id), size);
    let dumps = [
        (
            "layout_gpt_4.bin",
            ioctl(&handle, code::DISK_GET_DRIVE_LAYOUT_EX, &[], 2048),
        ),
        ("device_nvme.bin", property(prop::DEVICE, 512)),
        ("seek_penalty.bin", property(prop::SEEK_PENALTY, 64)),
        ("trim.bin", property(prop::TRIM, 64)),
        ("alignment.bin", property(prop::ALIGNMENT, 64)),
        ("temperature.bin", property(prop::TEMPERATURE, 128)),
        (
            "nvme_health.bin",
            ioctl(&handle, code::STORAGE_QUERY_PROPERTY, &nvme_query(), 560),
        ),
        (
            "geometry.bin",
            ioctl(&handle, code::DISK_GET_DRIVE_GEOMETRY_EX, &[], 256),
        ),
        (
            "attributes.bin",
            ioctl(&handle, code::DISK_GET_DISK_ATTRIBUTES, &[], 16),
        ),
    ];
    for (name, reply) in dumps {
        match reply {
            Ok(bytes) => {
                println!("{name}: {} bytes", bytes.len());
                std::fs::write(folder.join(name), bytes).expect("write the dump");
            }
            Err(error) => println!("{name}: {error}"),
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only.");
}
