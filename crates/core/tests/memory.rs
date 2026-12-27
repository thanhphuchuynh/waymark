//! What a sync round takes at its peak, in a test binary of its own: the count is of the whole
//! process. SQLite's own memory isn't in it.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use waymark_core::crypto::Key;
use waymark_core::*;

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: hands everything to the system's allocator, unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        PEAK.fetch_max(
            NOW.fetch_add(layout.size(), Relaxed) + layout.size(),
            Relaxed,
        );
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(p, layout) }
    }
}
#[global_allocator]
static COUNTING: Counting = Counting;

/// Bytes that `f` holds at its peak, beyond those from before it.
fn peak(f: impl FnOnce()) -> usize {
    let before = NOW.load(Relaxed);
    PEAK.store(before, Relaxed);
    f();
    PEAK.load(Relaxed) - before
}

/// What a device takes at its peak when a pin arrives for a note that had a lock, and `typed` keys
/// typed under it.
fn a_pin_arrives(typed: usize) -> usize {
    let dirs = [(); 3].map(|_| tempfile::tempdir().unwrap());
    let key = Key([7; 32]);
    let folder = FolderStore::new(dirs[2].path());
    let [mut mac, mut pad] = [0, 1].map(|i| Vault::open(dirs[i].path()).unwrap());
    let id = mac.create_note(None).unwrap().id;
    mac.set_up_lock("a password", None, None).unwrap();
    mac.lock_note(&id).unwrap();
    for from in 0..typed {
        let (to, insert) = (from, "a".into());
        mac.apply_edit(&id, &[TextChange { from, to, insert }])
            .unwrap();
    }
    mac.remove_lock(&id).unwrap();
    mac.sync(&folder, &key, "Mac").unwrap();
    pad.sync(&folder, &key, "iPad").unwrap();
    let pinned = MetaPatch {
        pinned: Some(true),
        ..Default::default()
    };
    pad.update_meta(&id, &pinned).unwrap();
    pad.sync(&folder, &key, "iPad").unwrap();
    drop(mac);
    let mut mac = Vault::open(dirs[0].path()).unwrap();
    mac.note(&id).unwrap(); // loaded: that takes what it takes
    let peak = peak(|| drop(mac.sync(&folder, &key, "Mac").unwrap()));
    assert!(mac.note(&id).unwrap().0.pinned);
    peak
}

/// The rule for what comes late looks into the history of the note and of the workspace, where each
/// key typed in a locked note leaves its date. It keeps none of that, and never holds it all at once.
#[test]
fn a_change_of_a_once_locked_note_takes_no_memory_for_the_text_typed() {
    let (short, long) = (a_pin_arrives(10), a_pin_arrives(5_000));
    assert!(long < short + 1_500_000, "{short} {long}");
}
