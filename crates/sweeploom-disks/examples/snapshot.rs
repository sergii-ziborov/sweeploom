//! Prints this machine's disks, partitions and health through the real backend. Read-only: no
//! admin rights, no write of any kind. `cargo run -p sweeploom-disks --example snapshot`.

use std::time::Instant;

use sweeploom_disks::{Disk, Platform, backend};

fn platform() -> Platform {
    if cfg!(windows) {
        Platform::Windows
    } else if cfg!(target_os = "macos") {
        Platform::MacFull
    } else {
        Platform::Linux
    }
}

fn gib(bytes: u64) -> String {
    format!("{:.1} GiB", bytes as f64 / (1u64 << 30) as f64)
}

fn print_disk(disk: &Disk) {
    println!(
        "Disk {} | {} | {:?} {:?} | {:?} | {} | seek_penalty {:?} trim {:?} | id {}",
        disk.id.number,
        disk.model,
        disk.bus,
        disk.media,
        disk.style,
        gib(disk.size),
        disk.seek_penalty,
        disk.trim,
        disk.id.unique,
    );
    if let Some(error) = &disk.error {
        println!("  error: {error}");
    }
    for part in &disk.partitions {
        let volume = part.volume.as_ref().map_or_else(String::new, |volume| {
            format!(
                " | {:?} {} {:?} label {:?} {} used of {} | {:?}",
                volume.letters,
                volume.fs_name,
                volume.fs,
                volume.label,
                gib(volume.total.saturating_sub(volume.free)),
                gib(volume.total),
                volume.bitlocker,
            )
        });
        println!(
            "  #{} {:?} at {} size {} ({}){volume}",
            part.number, part.kind, part.extent.offset, part.extent.size, part.type_id,
        );
    }
    for gap in &disk.free {
        println!("  free at {} size {}", gap.offset, gap.size);
    }
}

fn main() {
    let backend = backend(platform());
    let started = Instant::now();
    let snapshot = match backend.snapshot() {
        Ok(snapshot) => snapshot,
        Err(error) => {
            eprintln!("snapshot failed: {error}");
            std::process::exit(1);
        }
    };
    let took = started.elapsed();
    for disk in &snapshot.disks {
        print_disk(disk);
        match backend.health(&disk.id) {
            Ok(health) => println!(
                "  health {:?} temp {:?} C (warn {:?}, crit {:?}) nvme {:?}",
                health.status,
                health.temperature_c,
                health.temperature_warn_c,
                health.temperature_crit_c,
                health.nvme,
            ),
            Err(error) => println!("  health unreadable: {error}"),
        }
    }
    println!("host: {:?}", snapshot.host);
    println!("notes: {:?}", snapshot.notes);
    println!(
        "elevated: {} | snapshot took {} ms",
        snapshot.elevated,
        took.as_millis()
    );
}
