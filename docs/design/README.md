# Designs

Design happens here, in this folder. Don't edit or create designs on claude.ai; the old artifacts are only a backup (copied 2026-12-25).

- `waymark/`: current Waymark mockups. `canvas.json` lists each board's title and position.
- `notedrive-v1/`: earlier layout exploration.
- `notedrive-web/index.html`: earlier single-page mockup.
- `notedrive-v1-architecture.md`: the first architecture and UI/UX doc (outdated).

Specs that link `claude.ai/artifact/QZThPjza898MaK3phnrQCj` mean `waymark/`; board `MacLocked` is `waymark/MacLocked.dc.html`.

Start at `waymark/index.html`: it lists every board and links to each of its states (`MacLocked.dc.html?state=Unlocked&appearance=Light`).

A `.dc.html` board is drawn by `support.js`, which loads React from cdn.jsdelivr.net, so it needs a network connection. A plain `.html` board is drawn by `kit.js` and `kit.css` and works offline.
