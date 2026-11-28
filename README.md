<p align="center"><img src="assets/icon.svg" alt="brewx" width="128"></p>

# brewx

![Status: Still In Early Development](https://img.shields.io/badge/status-still%20in%20early%20development-orange)

An emulator for **Qualcomm BREW 1.0 to 3.1** feature-phone applications, written in Rust. It is
the sibling of [zeebx-emu](https://github.com/ZeebxTeam/zeebx-emu) — which emulates the Zeebo
(BREW 4.0.2) — and is built on the same platform core, the
[`zeebx-core`](https://crates.io/crates/zeebx-core) crate.

**Status:** early. Games boot on an ARM JIT (Dynarmic), draw and play sound: Asteroids is
playable, and about a quarter of the test corpus reaches its menus. MIDI, WAVE, CMX and QCELP
sound is decoded; SMAF still plays in silence.

## Features

- BREW version **automatic or manual** (1.0, 1.1, 2.0, 2.1, 3.0, 3.1)
- Screen resolution **automatic or manual** (presets from 128x128 to 240x400, or any `WxH`)
- Detection shows its confidence and evidence, so you know when to force a value —
  see [`docs/detection.md`](docs/detection.md)
- Frontends: `brewx-headless` (command line) and `brewx-qt` (Qt 6)

## Building

Rust 1.93+. The interface needs **Qt 6** (found through `qmake6`, `qmake` or `QMAKE`).

```bash
cargo build --release -p brewx-headless
cargo build --release -p brewx-standalone-qt

./target/release/brewx-headless info path/to/game
./target/release/brewx-qt path/to/game
```

A game can be a `.mod`, a `.mif` or a folder (a whole handset dump included). Archives are not
opened directly: extract them first.

## Nightly builds

Every night at 02:00 BRT a GitHub Actions run builds Windows x64 and Linux x64, publishes them
as the rolling [`nightly`](https://github.com/ZeebxTeam/brewx-emu/releases/tag/nightly)
prerelease and refreshes the download page at
<https://zeebxteam.github.io/brewx-emu/>. Both binaries are stamped with the build
(`--version` prints it), and `brewx-qt` checks for a newer nightly at startup, downloads it,
verifies the SHA-256 from the manifest and swaps the folder with a helper after the emulator
closes. `brewx-headless update [--check]` does the same from the command line.

The pipeline lives in `.github/workflows/nightly.yml`; the site in `site/` is deployed by
`.github/workflows/pages.yml` and reads the release manifest at load time.

## License

GPL-2.0-or-later — see [`LICENSE`](LICENSE). brewx ships no games and no firmware: use your own
dumps.

The library and `brewx-headless` link only GPLv2-compatible code. `brewx-qt` does not: Qt and
`cpal` (the sound card) are licensed in ways compatible with GPLv3 but not GPLv2, so a built
`brewx-qt` is distributed under GPLv3 — which the "or later" allows, as in zeebx-emu.
