use super::super::files::tests::{Folder, bytes};
use super::*;

/// (A megabyte a segment, four of them, and nothing to leave free.)
const SMALL: Limits = Limits { most: 4 << 20, segment: 1 << 20, leaves: 0 };

fn key(i: u32) -> Key {
    let mut key = [7; KEY];
    key[..4].copy_from_slice(&i.to_le_bytes());
    Key(key)
}

fn new(i: u32, n: usize) -> New {
    New { key: key(i), name: format!("g:\\{i}.x").into(), bytes: bytes(n, i) }
}

fn put(cache: &Cache, i: u32, n: usize) {
    cache.write(&new(i, n), &mut Vec::new()).unwrap();
}

fn there(cache: &Cache, i: u32, n: usize) -> bool {
    let mut out = vec![0; n + 5];
    let got = cache.get(&key(i), &format!("g:\\{i}.x"), &mut out, &mut Vec::new());
    got.is_some_and(|got| {
        assert!(got == n && out[..n] == bytes(n, i) && out[n..] == [0; 5], "what is there is what was kept");
        true
    })
}

#[test]
fn what_is_kept_comes_back_packed_or_not() {
    let folder = Folder::new("cache-round");
    let cache = Cache::open(&folder.0, SMALL).unwrap();
    put(&cache, 1, 100_000);
    let flat = New { key: key(2), name: "g:\\2.x".into(), bytes: vec![3; 100_000] };
    cache.write(&flat, &mut Vec::new()).unwrap();
    assert!(there(&cache, 1, 100_000) && !there(&cache, 3, 10));
    let mut out = vec![0; 100_000];
    assert_eq!(cache.get(&key(2), "g:\\2.x", &mut out, &mut Vec::new()), Some(100_000));
    assert!(out == flat.bytes && read(&cache.known).entries[&key(2)].place.packed < 10_000);
    assert_eq!(cache.get(&key(2), "g:\\other", &mut out, &mut Vec::new()), None);
}

#[test]
fn a_full_one_lets_go_while_others_read() {
    let folder = Folder::new("cache-full");
    let cache = Cache::open(&folder.0, SMALL).unwrap();
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while !done.load(Relaxed) {
                    (0..200).for_each(|i| _ = there(&cache, i, 60_000));
                }
            });
        }
        (0..200).for_each(|i| put(&cache, i, 60_000));
        done.store(true, Relaxed);
    });
    assert!(cache.let_go.load(Relaxed) > 0 && there(&cache, 199, 60_000));
    let on_disk: u64 = std::fs::read_dir(&folder.0).unwrap().map(|e| e.unwrap().metadata().unwrap().len()).sum();
    assert!(on_disk <= SMALL.most + (64 << 10), "{on_disk}");
}

#[test]
fn what_is_used_again_is_taken_along() {
    let folder = Folder::new("cache-along");
    let cache = Cache::open(&folder.0, SMALL).unwrap();
    put(&cache, 0, 60_000);
    (0..20).for_each(|_| assert!(there(&cache, 0, 60_000)));
    // (Seventeen fill a segment. Those of the first are not used again, all later ones twice, so the first is the one that goes.)
    (1..17).for_each(|i| put(&cache, i, 60_000));
    let mut i = 17;
    while cache.let_go.load(Relaxed) == 0 && i < 200 {
        put(&cache, i, 60_000);
        (0..2).for_each(|_| _ = there(&cache, i, 60_000));
        i += 1;
    }
    assert!(there(&cache, 0, 60_000) && !there(&cache, 1, 60_000));
}

#[test]
fn a_cut_index_and_a_cut_segment_keep_what_is_whole() {
    let folder = Folder::new("cache-cut");
    {
        let cache = Cache::open(&folder.0, SMALL).unwrap();
        (0..4).for_each(|i| put(&cache, i, 60_000));
    }
    let cut = |kind: &str, by: u64| {
        let file = OpenOptions::new().write(true).open(path(&folder.0, 0, kind)).unwrap();
        file.set_len(file.metadata().unwrap().len() - by).unwrap();
    };
    cut("idx", 10);
    {
        let cache = Cache::open(&folder.0, SMALL).unwrap();
        assert!(there(&cache, 0, 60_000) && there(&cache, 2, 60_000) && !there(&cache, 3, 60_000));
        put(&cache, 3, 60_000);
        assert!(there(&cache, 3, 60_000));
    }
    cut("seg", 10);
    let cache = Cache::open(&folder.0, SMALL).unwrap();
    assert!(there(&cache, 2, 60_000) && !there(&cache, 3, 60_000));
}

#[test]
fn a_damaged_entry_is_none() {
    let folder = Folder::new("cache-damaged");
    let cache = Cache::open(&folder.0, SMALL).unwrap();
    put(&cache, 1, 60_000);
    write_at(&lock(&cache.writing).newest.as_ref().unwrap().data, &[0xAA; 16], 100).unwrap();
    assert!(!there(&cache, 1, 60_000));
    put(&cache, 1, 60_000);
    assert!(there(&cache, 1, 60_000));
}

#[test]
fn what_was_used_counts_in_the_next_run() {
    let folder = Folder::new("cache-counts");
    {
        let cache = Cache::open(&folder.0, SMALL).unwrap();
        put(&cache, 1, 60_000);
        assert!(there(&cache, 1, 60_000) && there(&cache, 1, 60_000));
        cache.save();
    }
    let cache = Cache::open(&folder.0, SMALL).unwrap();
    assert!(there(&cache, 1, 60_000));
    let known = read(&cache.known);
    let entry = &known.entries[&key(1)];
    assert_eq!((cache.run, entry.hits.load(Relaxed), entry.runs.load(Relaxed)), (2, 4, 2));
}
