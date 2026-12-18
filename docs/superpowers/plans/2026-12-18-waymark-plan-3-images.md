# Waymark Plan 3: Images

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Pasting or dropping a screenshot into a note stores it locally, shows it in the preview, and syncs it encrypted to the other devices.

**Architecture:**
- Images are stored content-addressed at `<data>/images/<sha256>.<ext>` and referenced as `![](wm-img://<sha256>)`.
- The app serves them through a `wm-img` URI scheme.
- Sync uploads each image once, as the sealed blob `blobs/<id>`. Its name is `id = sha256(master key ‖ image hash)`, so the folder never reveals which known image it holds.

**Spec:** docs/superpowers/specs/2026-12-18-waymark-design.md, section Images.

## Global Constraints

- Limit: 20 MB per image. Accepted types: PNG, JPEG, GIF and WebP, sniffed from magic bytes. SVG is rejected because it can carry script.
- An image is deleted locally and remotely only when no note, including trashed notes, references it, and its local file is older than the 30-day grace period.

## Review Focus

1. **A non-image or oversized paste:** a clear error; nothing is stored. Task 1.
2. **The same image pasted twice or on two devices:** stored once and uploaded once. Tasks 1 and 2.
3. **A blob that is tampered with or still uploading:** skipped and retried, never stored under a wrong hash. Task 2.
4. **An image still referenced only by a trashed note:** kept. Task 3.
5. **`wm-img` links in note HTML:** these must not become a way around sanitization. Only the exact form `wm-img://<64 hex>` is rewritten. Task 4.

### Task 1: Core image store

- `Vault::add_image(bytes) -> Result<String /*hash*/>`
- `Vault::image(hash) -> Result<(Vec<u8>, &'static str /*mime*/)>`
- Tests:
  - `image_is_stored_once_by_content`
  - `non_images_and_huge_files_are_rejected`

### Task 2: Images in sync

- A sync round uploads local images missing from `state.blobs` and downloads remote blobs missing from it. A download's hash is verified before it is stored.
- Tests:
  - `images_reach_the_other_device`
  - `blob_names_do_not_reveal_image_hashes`
  - `damaged_blob_is_skipped_and_retried`

### Task 3: Garbage collection

- `Vault::collect_images(now_ms) -> Vec<String>` deletes unreferenced images past the grace period. Sync also removes their blobs.
- Test: `unreferenced_images_go_after_grace_but_trashed_references_keep_them`.

### Task 4: App

- A `wm-img` protocol serves `Vault::image`.
- The renderer rewrites `wm-img://<hash>` with `convertFileSrc`, and DOMPurify allows that URL.
- The CSP `img-src` allows the scheme.
- Pasting or dropping image files in the editor calls `add_image` (raw bytes) and inserts `![](wm-img://<hash>)`.
- Tests:
  - render: the image link is rewritten, and other schemes stay blocked.
  - App: a pasted image file inserts its link.
