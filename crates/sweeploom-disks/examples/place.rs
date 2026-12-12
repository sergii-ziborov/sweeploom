//! Places files on the cluster map of a volume and prints how long it took. Read-only: it asks
//! for the extents of files (access 0), never their contents. Every folder directly under the
//! given parent becomes a root of up to 40 files.
//! `cargo run -p sweeploom-disks --example place -- <parent folder>`.

#[cfg(windows)]
fn main() {
    use std::sync::atomic::AtomicBool;
    use std::time::Instant;
    use sweeploom_disks::win::backend::WinBackend;
    use sweeploom_disks::win::volumes::volume_of_path;
    use sweeploom_disks::{DiskBackend, SampleInput, SpaceClass};

    let Some(parent) = std::env::args_os().nth(1).map(std::path::PathBuf::from) else {
        eprintln!("usage: place <parent folder>");
        std::process::exit(2);
    };
    let Some(volume) = volume_of_path(&parent) else {
        eprintln!("no volume for {}", parent.display());
        std::process::exit(1);
    };
    let roots: Vec<_> = std::fs::read_dir(&parent)
        .expect("read the parent folder")
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| (entry.path(), SpaceClass::Easy, 0))
        .collect();
    println!("{} roots on {}", roots.len(), volume.0);
    let input = SampleInput { volume, roots };
    let started = Instant::now();
    let mut last = (0, 0);
    let map = WinBackend
        .place(&input, &AtomicBool::new(false), &mut |done, total| {
            last = (done, total);
        })
        .expect("place");
    let fragmented = map.files.iter().filter(|file| file.fragments > 8).count();
    println!(
        "placed {} of {} sampled ({} skipped) in {} ms; progress ended at {:?}; {} clusters of {} bytes; {} files with more than 8 fragments",
        map.files.len(),
        map.sampled,
        map.skipped,
        started.elapsed().as_millis(),
        last,
        map.total_clusters,
        map.cluster_bytes,
        fragmented,
    );
    if let Some(file) = map.files.first() {
        println!(
            "first: {} runs {:?}",
            file.path.display(),
            file.runs.first()
        );
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows only.");
}
