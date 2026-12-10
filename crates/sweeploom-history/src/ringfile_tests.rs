use std::fs;

use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rec {
    at: u32,
    value: u64,
}

impl Record for Rec {
    const SIZE: usize = 12;
    const KIND: u16 = 1;

    fn at(&self) -> u32 {
        self.at
    }

    fn write(&self, out: &mut [u8]) {
        out[..4].copy_from_slice(&self.at.to_le_bytes());
        out[4..12].copy_from_slice(&self.value.to_le_bytes());
    }

    fn read(bytes: &[u8]) -> Self {
        Self {
            at: u32::from_le_bytes(bytes[..4].try_into().unwrap()),
            value: u64::from_le_bytes(bytes[4..12].try_into().unwrap()),
        }
    }
}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sweeploom-ring-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn filled(cap: usize, count: u32) -> Ring<Rec> {
    let mut ring = Ring::new(cap);
    for n in 1..=count {
        ring.push(Rec {
            at: n * 60,
            value: u64::from(n) * 7,
        });
    }
    ring
}

#[test]
fn the_newest_overwrite_the_oldest_and_iteration_runs_oldest_first() {
    let ring = filled(4, 6);
    let values: Vec<u64> = ring.iter().map(|r| r.value).collect();
    assert_eq!(values, [21, 28, 35, 42]);
    assert_eq!(ring.iter().next_back().unwrap().value, 42);
    assert_eq!(ring.since(300).count(), 2);
    assert_eq!(ring.len(), 4);
    let mut ring = ring;
    ring.last_mut().unwrap().value = 1;
    assert_eq!(ring.iter().last().unwrap().value, 1);
    assert!(Ring::<Rec>::new(3).last_mut().is_none());
    assert!(Ring::<Rec>::new(0).is_empty() && Ring::<Rec>::new(0).capacity() == 1);
}

#[test]
fn a_ring_round_trips_at_every_fill_level_and_after_wrap() {
    let dir = dir("round");
    for count in [0, 1, 3, 4, 5, 9, 40] {
        let ring = filled(4, count);
        let path = series_file(&dir, "t", "id", 0);
        save_atomic(&path, "id", 0, &ring).unwrap();
        let back: Ring<Rec> = load(&path, "id", 0, 4);
        assert_eq!(
            back.iter().copied().collect::<Vec<_>>(),
            ring.iter().copied().collect::<Vec<_>>(),
            "{count}"
        );
    }
    assert!(!dir.join("t.bad").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_file_written_with_another_capacity_keeps_the_newest_that_fit() {
    let dir = dir("cap");
    let path = series_file(&dir, "c", "id", 1);
    save_atomic(&path, "id", 1, &filled(6, 6)).unwrap();
    let small: Ring<Rec> = load(&path, "id", 1, 3);
    assert_eq!(
        small.iter().map(|r| r.value).collect::<Vec<_>>(),
        [28, 35, 42]
    );
    let big: Ring<Rec> = load(&path, "id", 1, 10);
    assert_eq!(big.len(), 6);
    let _ = fs::remove_dir_all(&dir);
}

fn damaged(name: &str, edit: impl FnOnce(&mut Vec<u8>)) {
    let dir = dir(name);
    let path = dir.join("x.m.ring");
    save_atomic(&path, "id", 0, &filled(4, 4)).unwrap();
    let mut bytes = fs::read(&path).unwrap();
    edit(&mut bytes);
    fs::write(&path, bytes).unwrap();
    let ring: Ring<Rec> = load(&path, "id", 0, 4);
    assert!(ring.is_empty(), "{name}: starts empty");
    assert!(
        dir.join("x.m.ring.bad").exists(),
        "{name}: the bad file is kept"
    );
    assert!(!path.exists(), "{name}: the bad file moved away");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn every_kind_of_damage_gives_an_empty_ring_and_a_bad_file() {
    damaged("magic", |b| b[0] = b'X');
    damaged("version", |b| b[4] = 9);
    damaged("kind", |b| b[6] = 3);
    damaged("size", |b| b[8] = 13);
    damaged("tier", |b| b[10] = 1);
    damaged("cap0", |b| b[12..16].copy_from_slice(&0_u32.to_le_bytes()));
    damaged("next", |b| b[16..20].copy_from_slice(&4_u32.to_le_bytes()));
    damaged("len", |b| b[20..24].copy_from_slice(&5_u32.to_le_bytes()));
    damaged("id", |b| b[32] = b'z');
    damaged("short", |b| b.truncate(HEADER + 5));
    damaged("tiny", |b| b.truncate(10));
}

#[test]
fn a_second_bad_file_replaces_the_first_and_a_missing_file_is_just_empty() {
    let dir = dir("twice");
    let path = dir.join("y.m.ring");
    for round in 0_u8..2 {
        fs::write(&path, [round; 200]).unwrap();
        assert!(load::<Rec>(&path, "id", 0, 4).is_empty());
    }
    assert_eq!(
        fs::read(dir.join("y.m.ring.bad")).unwrap()[0],
        1,
        "one bad file, the latest"
    );
    assert!(load::<Rec>(&dir.join("nothing.ring"), "id", 0, 4).is_empty());
    assert!(!dir.join("nothing.ring.bad").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_save_leaves_the_old_file_and_no_temp_file() {
    let dir = dir("atomic");
    let path = dir.join("z.m.ring");
    save_atomic(&path, "id", 0, &filled(4, 2)).unwrap();
    let before = fs::read(&path).unwrap();
    // A directory sits where the temp file must be created, so the write cannot start.
    fs::create_dir(dir.join("z.m.ring.tmp")).unwrap();
    assert!(save_atomic(&path, "id", 0, &filled(4, 4)).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn ids_are_cut_on_a_character_boundary_and_still_match() {
    let long = "é".repeat(40);
    let field = id_field(&long);
    assert!(
        std::str::from_utf8(&field[..64]).is_ok(),
        "64 bytes of two-byte letters fit exactly"
    );
    let odd = format!("a{}", "é".repeat(40));
    let cut = id_field(&odd);
    let end = cut.iter().rposition(|b| *b != 0).unwrap() + 1;
    assert!(std::str::from_utf8(&cut[..end]).is_ok());
    let dir = dir("longid");
    let path = dir.join("l.m.ring");
    save_atomic(&path, &odd, 0, &filled(4, 3)).unwrap();
    assert_eq!(load::<Rec>(&path, &odd, 0, 4).len(), 3);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_name_hash_is_stable() {
    assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(fnv1a64(b"foobar"), 0x8594_4171_f739_67e8);
    let name = series_file(Path::new("m"), "disk", "foobar", 1);
    assert_eq!(name, Path::new("m").join("disk-85944171f73967e8.h.ring"));
    assert!(
        series_file(Path::new("m"), "host", "x", 0)
            .to_string_lossy()
            .ends_with(".m.ring")
    );
}
