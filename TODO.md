# TODO

Live list of what is left, kept short enough to read in one screen. Check items off with the
commit that closes them; details that outlive an item belong in `docs/runtime.md`.

State as of `833e8bd` (CMX and QCP decoding): MIDI, WAVE, CMX and QCELP play; SMAF is still
silent and `ISound` is not implemented.

## Close the sound work

- [ ] **Update the docs that now say the opposite.** `docs/runtime.md` "Sound" still says the
      formats other than MIDI/WAVE play in silence, and "Known gaps" still says there is no CMX
      or QCP decoder. `AGENTS.md` roadmap item 4 still lists CMX and QCP next to SMAF.
- [ ] **Report why a CMX fails.** `audio::decode` keeps only `.ok()` from `cmx::decode`, so the
      `Err` string written "for the report" never reaches it: `machine/media.rs` names the format
      and nothing else. Pass the reason through to `Machine::missing`.
- [ ] **Document the corpus tests.** `cmx::tests::real_files_decode` and
      `qcelp::tests::real_files_decode_cleanly` are `#[ignore]` behind `BREWX_CMX_DIR` and
      `BREWX_QCP_DIR`, and nothing in the repo says how to fill those folders (the `cmid` are
      inside `.bar` files). A `scripts/` helper that carves them out, or a paragraph in the docs.
- [ ] **Test the QCP container without the corpus.** `decode_qcp` has no non-ignored test:
      EVRC/SMV GUIDs must give `None` (silence, not noise), a truncated `RIFF` must not panic, and
      an unknown chunk must be skipped.
- [ ] **Re-run the sweep and record the numbers.** `brewx-headless run roms/_extracted --frames
      300` before/after this commit: the six CMX and twelve QCP titles should stop reporting a
      missing sound, and no title may regress. Then listen: Orcs & Elves 1 and 2 (CMX), Samurai
      and Blitzkrieg (`--audio`, QCP).
- [ ] **Check the license note reaches the docs.** The QCELP port is LGPL-2.1-or-later (FFmpeg
      authors, header in `src/audio/qcelp/mod.rs`); the README states the project's license but
      not this attribution.
- [ ] **Tidy `cmx.rs`.** `let _ = at;` in the control loop and `Stored::codec`, which exists only
      to compare continuation, are leftovers.

## Sound backlog (roadmap item 4)

- [ ] **SMAF (`MMMD`)** — eleven titles, the largest format left. Start from the real files in
      `roms/`, as was done for CMX (which turned out to be all wave profile).
- [ ] **CMX score profile** (`cmid` type 1) is refused by name today; only worth reading if a
      title in `roms/` needs it.
- [ ] **`ISound`**: tones and vibration, still a vtable returning 0.

## Rest of the reach backlog

- [ ] `ITAPI`, `INetMgr`, `ISocket`, `ISprite`: vtables without behaviour.
- [ ] `ITextCtl` takes no input.
- [ ] `IMenuCtl`: own look, ignores `SetStyle`/`SetColors` and item images.
- [ ] `IFont`: menus without text (Street Fighter II) still rely on the built-in 8x8 font.
- [ ] BCI images are not decoded.
- [ ] Clipping glitches seen in the sweep.
- [ ] `GetDeviceInfoEx` items still unknown to the sweep.
- [ ] Per-version vtable differences found by the sweep (roadmap 5).
- [ ] Per-game persistence of version and resolution (roadmap 6).
