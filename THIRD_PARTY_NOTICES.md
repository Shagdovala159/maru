# Third-Party Notices

This project incorporates and adapts portions of the following third-party open-source software.

## KuroCat

- **Repository:** https://github.com/chanke17/KuroCat
- **License:** MIT License
- **Copyright:** Copyright (c) 2026 chanke17

### Adapted Components & Data

- `crates/cat-rig/tests/fixtures/golden.tsv` — rig coordinate golden test fixture from KuroCat (`tests/rig/golden.tsv`).
- `assets/rig.json` — 2.5D head/body coordinate rig specification adapted from KuroCat (`shared/rig.json`).
- `assets/music-players.json` — known music player registry adapted from KuroCat (`shared/music-players.json`).
- Rust re-implementations and parameter ports derived from KuroCat's design in:
  - `crates/cat-rig/` (2.5D spherical rig math and 16-button gamepad mapping)
  - `crates/cat-physics/` (spring constants and behavioral state thresholds)
  - `crates/cat-audio/src/dsp.rs` (modal cavity mechanical switch synthesis and purr DSP)
  - `crates/cat-renderer/src/peripherals.rs` and `crates/cat-renderer/src/maru.rs` (gamepad silhouette Bezier contour and continuous throat coordinate field)

### Original MIT License Text

```text
MIT License

Copyright (c) 2026 chanke17

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
