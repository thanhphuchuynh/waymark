use std::path::Path;
use waymark_core::crypto::{KdfParams, Key, VaultFile};
use waymark_core::*;

const DAY: i64 = 24 * 3600 * 1000;

fn png(seed: u8) -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend([seed; 64]);
    b
}
fn key() -> Key {
    VaultFile::create(
        "pw",
        KdfParams {
            m_kib: 64,
            t: 1,
            p: 1,
        },
    )
    .1
}
fn ins(s: &str) -> Vec<TextChange> {
    vec![TextChange {
        from: 0,
        to: 0,
        insert: s.into(),
    }]
}
fn names(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn image_is_stored_once_by_content() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let a = v.add_image(&png(1)).unwrap();
    assert_eq!(a.len(), 64);
    assert_eq!(v.add_image(&png(1)).unwrap(), a);
    assert_ne!(v.add_image(&png(2)).unwrap(), a);
    assert_eq!(names(&dir.path().join("images")).len(), 2);
    let (bytes, mime) = v.image(&a).unwrap();
    assert_eq!((bytes, mime), (png(1), "image/png"));
    assert!(v.image("../../etc/passwd").is_err());
}

#[test]
fn non_images_and_huge_files_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    assert!(v.add_image(b"<svg onload=alert(1)>").is_err());
    assert!(v.add_image(b"plain text").is_err());
    let mut huge = png(0);
    huge.resize(20 * 1024 * 1024 + 1, 0);
    assert!(v.add_image(&huge).is_err());
    assert!(v.add_image(b"\xff\xd8\xff\xe0jpeg").is_ok());
    assert!(names(&dir.path().join("images")).len() == 1);
}

struct Two {
    _d: Vec<tempfile::TempDir>,
    folder: FolderStore,
    key: Key,
    a: Vault,
    b: Vault,
}
fn two() -> Two {
    let d: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let (a, b) = (
        Vault::open(d[0].path()).unwrap(),
        Vault::open(d[1].path()).unwrap(),
    );
    Two {
        folder: FolderStore::new(d[2].path()),
        key: key(),
        a,
        b,
        _d: d,
    }
}

#[test]
fn images_reach_the_other_device_without_revealing_their_hash() {
    let mut t = two();
    let h = t.a.add_image(&png(7)).unwrap();
    let id = t.a.create_note(None).unwrap().id;
    t.a.apply_edit(&id, &ins(&format!("![](wm-img://{h})")))
        .unwrap();
    t.a.sync(&t.folder, &t.key, "A").unwrap();
    let blobs = names(&t.folder.root().join("blobs"));
    assert_eq!(blobs.len(), 1);
    assert!(!blobs[0].contains(&h));
    t.b.sync(&t.folder, &t.key, "B").unwrap();
    assert_eq!(t.b.image(&h).unwrap().0, png(7));
    t.a.add_image(&png(7)).unwrap();
    t.a.sync(&t.folder, &t.key, "A").unwrap();
    assert_eq!(
        names(&t.folder.root().join("blobs")).len(),
        1,
        "uploaded once"
    );
}

#[test]
fn damaged_blob_is_skipped_and_retried() {
    let mut t = two();
    let h = t.a.add_image(&png(9)).unwrap();
    t.a.sync(&t.folder, &t.key, "A").unwrap();
    let blob = t
        .folder
        .root()
        .join("blobs")
        .join(&names(&t.folder.root().join("blobs"))[0]);
    let good = std::fs::read(&blob).unwrap();
    std::fs::write(&blob, &good[..good.len() / 2]).unwrap(); // still uploading
    let r = t.b.sync(&t.folder, &t.key, "B").unwrap();
    assert!(r.skipped >= 1);
    assert!(t.b.image(&h).is_err());
    std::fs::write(&blob, &good).unwrap();
    t.b.sync(&t.folder, &t.key, "B").unwrap();
    assert_eq!(t.b.image(&h).unwrap().0, png(9));
}

#[test]
fn unreferenced_images_go_after_grace_but_trashed_references_keep_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let kept = v.add_image(&png(1)).unwrap();
    let in_trash = v.add_image(&png(2)).unwrap();
    let orphan = v.add_image(&png(3)).unwrap();
    let a = v.create_note(None).unwrap().id;
    v.apply_edit(&a, &ins(&format!("![](wm-img://{kept})")))
        .unwrap();
    let b = v.create_note(None).unwrap().id;
    v.apply_edit(&b, &ins(&format!("see ![x](wm-img://{in_trash})")))
        .unwrap();
    v.trash_note(&b).unwrap();
    assert!(
        v.collect_images(now_ms()).unwrap().is_empty(),
        "within the grace period nothing goes"
    );
    assert_eq!(
        v.collect_images(now_ms() + 31 * DAY).unwrap(),
        vec![orphan.clone()]
    );
    assert!(v.image(&orphan).is_err());
    assert!(v.image(&kept).is_ok() && v.image(&in_trash).is_ok());
}

#[test]
fn grace_period_counts_from_when_an_image_stopped_being_used() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let h = v
        .add_image(&[b"\x89PNG\r\n\x1a\n".as_slice(), &[7; 16]].concat())
        .unwrap();
    let id = v.create_note(None).unwrap().id;
    let link = format!("![](wm-img://{h})");
    v.apply_edit(
        &id,
        &[TextChange {
            from: 0,
            to: 0,
            insert: link.clone(),
        }],
    )
    .unwrap();
    let day = 24 * 3600 * 1000;
    let t0 = now_ms();
    // Pasted 40 days ago and in use the whole time:
    let f = std::fs::File::options()
        .write(true)
        .open(dir.path().join(format!("images/{h}.png")))
        .unwrap();
    f.set_modified(
        std::time::UNIX_EPOCH + std::time::Duration::from_millis((t0 - 40 * day) as u64),
    )
    .unwrap();
    assert!(v.collect_images(t0).unwrap().is_empty());
    // The user cuts the paragraph (to paste it back later):
    v.apply_edit(
        &id,
        &[TextChange {
            from: 0,
            to: link.encode_utf16().count(),
            insert: String::new(),
        }],
    )
    .unwrap();
    assert!(
        v.collect_images(t0 + 1000).unwrap().is_empty(),
        "just stopped being used: keep for 30 days"
    );
    assert_eq!(v.collect_images(t0 + 31 * day).unwrap(), vec![h]);
}

/// An import stores a note's images before the note, and a sync round can come in between.
#[test]
fn an_unused_image_added_again_gets_its_30_days_anew() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let hash = v.add_image(&png(5)).unwrap();
    let file = std::fs::File::options()
        .write(true)
        .open(dir.path().join(format!("images/{hash}.png")));
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 24 * 3600);
    file.unwrap().set_modified(long_ago).unwrap();
    assert_eq!(v.add_image(&png(5)).unwrap(), hash);
    assert!(v.collect_images(now_ms()).unwrap().is_empty());
    assert!(v.image(&hash).is_ok());
}

#[test]
fn the_same_image_pasted_on_two_devices_is_uploaded_once() {
    let d: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let (mut a, mut b) = (
        Vault::open(d[0].path()).unwrap(),
        Vault::open(d[1].path()).unwrap(),
    );
    let f = FolderStore::new(d[2].path());
    a.add_image(&png(9)).unwrap();
    b.add_image(&png(9)).unwrap();
    let k = key();
    a.sync(&f, &k, "A").unwrap();
    let blob = std::fs::read_dir(d[2].path().join("blobs"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let t = std::fs::metadata(&blob).unwrap().modified().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    b.sync(&f, &k, "B").unwrap();
    assert_eq!(
        std::fs::metadata(&blob).unwrap().modified().unwrap(),
        t,
        "B rewrote a blob that was already there"
    );
}

fn m4a(brand: &[u8; 4]) -> Vec<u8> {
    let mut b = b"\0\0\0\x20ftyp".to_vec();
    b.extend(brand);
    b.resize(1024, 5);
    b
}
fn audio_samples() -> Vec<(Vec<u8>, &'static str)> {
    let mut out: Vec<_> = [b"M4A ", b"mp42", b"isom", b"M4B "]
        .map(|brand| (m4a(brand), "audio/mp4"))
        .into();
    out.push((b"ID3\x04\0\0payload".to_vec(), "audio/mpeg"));
    out.push((b"\xff\xfb\x90\0payload".to_vec(), "audio/mpeg"));
    out.push((b"RIFF\x24\0\0\0WAVEfmt payload".to_vec(), "audio/wav"));
    out
}

#[test]
fn audio_is_stored_and_read_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    for (bytes, mime) in audio_samples() {
        let (h, kind) = v.add_media(&bytes).unwrap();
        assert_eq!(kind, MediaKind::Audio);
        assert_eq!(v.media(&h).unwrap(), (bytes, mime));
    }
    assert_eq!(v.add_media(&png(1)).unwrap().1, MediaKind::Image);
    // Other ISO containers (video, HEIC) are not recordings.
    assert!(v.add_media(&m4a(b"heic")).is_err());
    assert!(v.add_media(&m4a(b"qt  ")).is_err());
}

#[test]
fn add_image_still_refuses_audio() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    for (bytes, _) in audio_samples() {
        let e = v.add_image(&bytes).unwrap_err().to_string();
        assert!(
            e.contains("only PNG, JPEG, GIF and WebP images can be added"),
            "{e}"
        );
    }
    assert!(names(&dir.path().join("images")).is_empty());
}

#[test]
fn gc_keeps_referenced_audio() {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    let samples = audio_samples();
    let kept = v.add_media(&samples[0].0).unwrap().0;
    let orphan = v.add_media(&samples[4].0).unwrap().0;
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(&id, &ins(&format!("![Talk](wm-audio://{kept})")))
        .unwrap();
    assert_eq!(
        v.collect_images(now_ms() + 31 * DAY).unwrap(),
        vec![orphan.clone()]
    );
    assert!(v.media(&kept).is_ok() && v.media(&orphan).is_err());
}

fn locked_vault() -> (tempfile::TempDir, Vault) {
    let dir = tempfile::tempdir().unwrap();
    let mut v = Vault::open(dir.path()).unwrap();
    v.set_up_lock("open sesame", None, None).unwrap();
    (dir, v)
}

#[test]
fn locked_media_kept_while_listed_and_collected_after_grace() {
    let (dir, mut v) = locked_vault();
    let id = v.create_note(None).unwrap().id;
    v.lock_note(&id).unwrap();
    let hash = v.add_media_for(&id, &png(1)).unwrap().0;
    v.apply_edit(&id, &ins(&format!("![](wm-img://{hash})")))
        .unwrap();
    v.flush().unwrap();
    let media = dir.path().join("media");
    let now = now_ms();
    // Listed: kept however old, with no key needed.
    v.lock_now().unwrap();
    assert!(v.collect_locked_media(now + 31 * DAY).unwrap().is_empty());
    assert_eq!(names(&media).len(), 1);
    v.unlock("open sesame").unwrap();
    let len = v.note(&id).unwrap().1.encode_utf16().count();
    v.apply_edit(
        &id,
        &[TextChange {
            from: 0,
            to: len,
            insert: String::new(),
        }],
    )
    .unwrap();
    v.flush().unwrap();
    // The grace period counts from when it was last seen listed.
    assert!(v.collect_locked_media(now + 32 * DAY).unwrap().is_empty());
    let gone = v.collect_locked_media(now + 62 * DAY).unwrap();
    assert_eq!(gone.len(), 1);
    assert!(names(&media).is_empty());
}

#[test]
fn a_locked_notes_still_plain_image_is_not_collected() {
    let (dir, mut v) = locked_vault();
    let hash = v.add_image(&png(2)).unwrap();
    let id = v.create_note(None).unwrap().id;
    v.apply_edit(&id, &ins(&format!("![](wm-img://{hash})")))
        .unwrap();
    v.flush().unwrap();
    let note = dir.path().join(format!("notes/{id}.loro"));
    let plain = std::fs::read(&note).unwrap();
    v.lock_note(&id).unwrap();
    v.add_image(&png(2)).unwrap(); // the plain file is here, as on a device that didn't lock
    // As on such a device before the sealed note arrives: only the plain note.
    std::fs::write(&note, plain).unwrap();
    std::fs::remove_file(dir.path().join(format!("notes/{id}.locked"))).unwrap();
    std::fs::remove_dir_all(dir.path().join("media")).unwrap();
    v.lock_now().unwrap();
    assert!(v.collect_images(now_ms() + 31 * DAY).unwrap().is_empty());
    // And with the plain note gone too, while a listed file's sealed copy isn't here.
    std::fs::remove_file(&note).unwrap();
    assert!(v.collect_images(now_ms() + 62 * DAY).unwrap().is_empty());
    assert!(v.image(&hash).is_ok());
}

/// A crash leaves the half-written file, plain: locking the note later wouldn't seal it.
#[test]
fn opening_the_vault_sweeps_what_a_cut_off_image_write_left() {
    let d = tempfile::tempdir().unwrap();
    let mut v = Vault::open(d.path()).unwrap();
    let hash = v.add_media(&png(1)).unwrap().0;
    drop(v);
    let images = d.path().join("images");
    let minutes = |n: u64| std::time::Duration::from_secs(n * 60);
    let put = |path: &Path, age| {
        std::fs::write(path, b"half").unwrap();
        let f = std::fs::File::options().write(true).open(path).unwrap();
        f.set_modified(std::time::SystemTime::now() - age).unwrap();
    };
    let of = |c: &str| c.repeat(64);
    let (old, young) = (format!(".{}.tmp", of("a")), format!(".{}.tmp", of("b")));
    put(&images.join(&old), minutes(61));
    put(&images.join(&young), minutes(55)); // another process may be writing it
    let similar = [
        format!(".{}.tmp", of("D")), // `A` would be `old` itself where case doesn't count
        format!(".{}.tmp", "a".repeat(63)),
        format!(".{}.tmp", of("g")),
        format!("{}.tmp", of("a")),
        format!(".{}.png.tmp", of("a")),
        format!(".{}.tmp.txt", of("a")),
        ".tmp".to_string(),
    ];
    for name in &similar {
        put(&images.join(name), minutes(600));
    }
    let elsewhere = d.path().join("notes").join(&old);
    put(&elsewhere, minutes(600));
    // Can't be deleted as a file, which is no reason not to open.
    std::fs::create_dir(images.join(format!(".{}.tmp", of("c")))).unwrap();
    let dir = std::fs::File::open(images.join(format!(".{}.tmp", of("c")))).unwrap();
    let _ = dir.set_modified(std::time::SystemTime::now() - minutes(600));

    let v = Vault::open(d.path()).unwrap();
    assert!(!images.join(&old).exists());
    assert!(images.join(&young).exists());
    for name in &similar {
        assert!(images.join(name).exists(), "{name}");
    }
    assert!(elsewhere.exists());
    assert_eq!(v.image(&hash).unwrap().0, png(1));
}
