//! Tests of file sampling for the cluster map. They create small files in a temp folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use super::{MAX_FILES, PER_FOLDER, collect, collect_with};
use crate::model_more::{SampleInput, SpaceClass};
use crate::model_volume::VolumeId;

/// A temp folder removed on drop.
struct Temp(PathBuf);

impl Temp {
    fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |t| t.as_nanos());
        let dir =
            std::env::temp_dir().join(format!("sl-sample-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, relative: &str, bytes: usize) -> PathBuf {
        let path = self.0.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, vec![1_u8; bytes]).unwrap();
        path
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn input(roots: Vec<(PathBuf, SpaceClass, u64)>) -> SampleInput {
    SampleInput {
        volume: VolumeId("v".to_owned()),
        roots,
    }
}

fn size_of(path: &Path) -> u64 {
    std::fs::metadata(path).unwrap().len()
}

#[test]
fn a_folder_root_gives_its_forty_largest_files_biggest_first() {
    let temp = Temp::new("folder");
    for index in 1..=60 {
        let dir = if index % 2 == 0 { "a" } else { "a/deeper" };
        temp.file(&format!("{dir}/f{index}.bin"), index * 10);
    }
    let roots = vec![(temp.0.join("a"), SpaceClass::Easy, 0)];
    let files = collect(&input(roots), &AtomicBool::new(false));
    assert_eq!(files.len(), PER_FOLDER);
    let sizes: Vec<u64> = files.iter().map(|(_, _, size)| *size).collect();
    assert_eq!(sizes[0], 600);
    assert_eq!(sizes[PER_FOLDER - 1], 210);
    assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]));
    assert!(files.iter().all(|(_, class, _)| *class == SpaceClass::Easy));
}

#[test]
fn a_file_root_is_taken_as_is_and_listed_once() {
    let temp = Temp::new("file");
    let path = temp.file("big.bin", 500);
    let roots = vec![
        (path.clone(), SpaceClass::Review, 12_345),
        (path.clone(), SpaceClass::Easy, 1),
        (temp.0.join("missing.bin"), SpaceClass::Easy, 1),
    ];
    let files = collect(&input(roots), &AtomicBool::new(false));
    assert_eq!(files, [(path, SpaceClass::Review, 12_345)]);
}

#[test]
fn a_file_root_without_a_size_reads_it() {
    let temp = Temp::new("size");
    let path = temp.file("x.bin", 77);
    let files = collect(
        &input(vec![(path.clone(), SpaceClass::Easy, 0)]),
        &AtomicBool::new(false),
    );
    assert_eq!(files[0].2, size_of(&path));
}

#[test]
fn all_roots_together_stop_at_four_hundred_files() {
    let temp = Temp::new("cap");
    let mut roots = Vec::new();
    for folder in 0..11 {
        for file in 0..PER_FOLDER {
            temp.file(&format!("d{folder}/f{file}.bin"), 10 + file);
        }
        roots.push((temp.0.join(format!("d{folder}")), SpaceClass::Easy, 0));
    }
    let files = collect(&input(roots), &AtomicBool::new(false));
    assert_eq!(files.len(), MAX_FILES);
}

#[test]
fn empty_files_are_not_worth_placing() {
    let temp = Temp::new("empty");
    temp.file("d/zero.bin", 0);
    temp.file("d/one.bin", 1);
    let files = collect(
        &input(vec![(temp.0.join("d"), SpaceClass::Easy, 0)]),
        &AtomicBool::new(false),
    );
    assert_eq!(files.len(), 1);
}

#[test]
fn the_time_budget_and_the_stop_flag_end_the_walk() {
    let temp = Temp::new("budget");
    let roots: Vec<_> = (0..20)
        .map(|index| (temp.file(&format!("r{index}.bin"), 5), SpaceClass::Easy, 5))
        .collect();
    let mut checks = 0;
    let mut expired = || {
        checks += 1;
        checks > 3
    };
    let few = collect_with(&input(roots.clone()), &AtomicBool::new(false), &mut expired);
    assert_eq!(few.len(), 3, "the injected clock ran out after three roots");
    let stop = AtomicBool::new(true);
    assert!(collect(&input(roots), &stop).is_empty());
    stop.store(false, Ordering::Relaxed);
}

#[cfg(unix)]
#[test]
fn symbolic_links_are_skipped() {
    let temp = Temp::new("links");
    let real = temp.file("d/real.bin", 100);
    std::os::unix::fs::symlink(&real, temp.0.join("d/link.bin")).unwrap();
    std::os::unix::fs::symlink(temp.0.join("d"), temp.0.join("d/loop")).unwrap();
    let roots = vec![
        (temp.0.join("d"), SpaceClass::Easy, 0),
        (temp.0.join("d/link.bin"), SpaceClass::Easy, 100),
    ];
    let files = collect(&input(roots), &AtomicBool::new(false));
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, real);
}
