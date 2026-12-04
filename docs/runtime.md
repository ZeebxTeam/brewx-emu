# Runtime: boot, dispatch and the `roms/` sweep

## Boot

1. `loader::load` builds the guest map from `zeebx-core`'s layout: module at `MODULE_BASE`
   (writable, with `.bss` slack), a readable null page, heap, stack, object region, the
   `AEEHelperFuncs` table and the vtables, whose slots all point into the trampoline range.
2. Before the module base sit `GET_HELPER_VER()` (base − 8) and `GET_HELPER()` (base − 4).
3. `AEEMod_Load(IShell*, AEEHelperFuncs*, IModule**)` runs; the game's own `AEEModGen` builds an
   `IModule` with its own vtable.
4. `IModule::CreateInstance` (slot 2) with the main applet ClassID from the `.mif`.
5. `IApplet::HandleEvent` (slot 2) with `EVT_APP_START`.
6. Timers (`ISHELL_SetTimer`) and callbacks (`ISHELL_Resume`) fire in deadline order. The clock
   is virtual — instructions / 100,000 per millisecond, plus jumps to the next deadline — so two
   runs give the same result.

Every jump into the trampoline range stops the core; `zeebx_core::brew::aee::decode` turns the
address into `(interface, slot)`, and dispatch goes by method name. Unimplemented methods return
`0` and are counted.

## `AEESTDLIB_VER`

`AEEModGen.c` refuses to load when `GET_HELPER_VER()` differs from the `AEESTDLIB_VER` of the SDK
it was built with, returning `EVERSIONNOTSUPPORT` (4) before any API call. zeebx-core writes the
4.0.2 value, `1`. In `roms/`:

| value     | games | note |
|-----------|-------|------|
| `0x10000` | 24    | older SDKs (Asteroids, MR2004, Spider-Man, Return of the King…) |
| `0x1`     | 59    | includes modules whose `AEEModGen` does not check at all |

`loader::required_helper_version` finds the ARM form of the check statically
(`ldr rX, [rY, #-8]` + `cmp rX, #imm`); Thumb and literal-pool forms are covered by retrying the
known values when `AEEMod_Load` refuses. The statically found value is also detection evidence:
it ties the module to an SDK generation.

## Sweep

```bash
./target/debug/brewx-headless run roms/_extracted --frames 300
```

One line per package, then the unimplemented methods and unsupported ClassIDs ranked by how
many games hit them — the backlog. First run (84 applets + 3 extension modules):

| stage reached   | games |
|-----------------|-------|
| `Running`       | 14 (9 complete 300 frames) |
| `Started`       | 6  |
| `AppletCreated` | 20 |
| `ModuleCreated` | 41 |
| `Loaded`        | 2  |

Top of the backlog: `IFileMgr::OpenFile` (20 games), `IDisplay::DrawRect` (16),
`ILicense::GetPurchaseInfo` (13), `IShell::LoadResObject` (13), `IDisplay::GetFontMetrics` and
`IDisplay::Update` (10). Most unsupported class: `0x01002000` (9), then `0x01014bc3` (7, the
OpenGL ES class zeebx-emu calls `AEECLSID_GL`).

## Second sweep: video, resources and files

With the framebuffer, `IDisplay`/`IGraphics`/`IImage`/`IBitmap`/`IDIB`, `.bar` resources,
`IFileMgr`/`IFile`, `IMemAStream` and `ISHELL_GetHandler`, **24 games run** (up from 14) and most
of them show recognizable screens: Asteroids is playable from title to gameplay with
`--keys 100:select`. Findings along the way:

- **Old `.bar` strings have no encoding byte.** Zeebo `.bar` files put one before Latin-1 text and
  `zeebx-core`'s `ResFile::string` always drops it; Asteroids packs `"Play"`, `"Menu"` back to
  back and showed "lay". `resources.rs` decodes strings itself (printable first byte = text).
- **Off-screen bitmaps must live in guest memory.** Games `QueryInterface` an `IBitmap` for
  `IDIB` to reach the pixels, and create 0x0 DIBs whose `pBmp`/`cx`/`cy`/`nPitch` they point at
  their own buffers. The guest struct is the truth; the host loads and stores around each call.
- Loading more resources can expose deeper paths: SHS used to idle after one frame, and now reads
  its files and dies in its own code after listing a directory (`IFileMgr::EnumInit` is a stub).

## Third sweep: the handset-era interfaces

**47 games run** (up from 24) and 35 complete the 300 frames (up from 13), with no title going
backwards. What changed:

- **Interfaces `zeebx-core` does not describe live in `machine/legacy.rs`.** The core's tables
  are BREW 4.0.2's; `ISoundPlayer`, `IMenuCtl`, `ITextCtl`, `IStatic`, `IDBMgr`, `ITAPI`,
  `INetMgr` and `ISprite` get vtables here, in a trampoline range the core does not use. Their
  methods are not implemented yet: the object exists, each call returns 0 and is counted under
  its real name. That alone was the wall for most titles — `0x01002000` (`ISoundPlayer`) was
  asked for by 17 games, which then called through the null pointer. Since handsets read zeros
  at address 0, "class not supported" resurfaces as a jump to `pc = 0` three calls later.
- **`GETAPPINSTANCE` during construction.** Games call it inside `IModule_CreateInstance`, after
  `AEEApplet_New` stored the applet through `ppObj` and before the call returns; the answer is
  what sits there.
- **`EVT_APP_START` carries an `AEEAppStart`** in `dwParam` (class, `IDisplay`, screen rectangle).
- **`EFILENOEXISTS` is `0x101`** (`FILE_ERROR + 1`). Wild 8 Ball asks `IFILEMGR_GetLastError` why
  `scores.dat` did not open and only creates it for that exact value.
- `IHeap` (12 games ask `CheckAvail`, and a `FALSE` reads as "no memory"), the string
  and memory helpers that were missing, `ISHELL_SendEvent`/`PostEvent`, `QueryClass`, and
  `GetDeviceInfoEx` answering `EUNSUPPORTED` instead of success over an untouched buffer.

Brew2Droid (github.com/samsixx6/Brew2Droid), an Android fork of zeebx-emu that also targets
handset BREW, was the cross-reference for the legacy ClassIDs and slot orders and pointed at the
file error value. Nothing else comes from it: most of its compatibility is keyed to the SHA-256
of specific module/`.mif` pairs (ABI exceptions, in-memory patches), which is the opposite of
detection with readable evidence. Worth revisiting there when their turn comes: the SMAF/CMF/QCP
audio decoders and the behaviour of the legacy controls.

## Controls and the record database

`machine/controls.rs` gives `IMenuCtl` (menu and soft keys), `IStatic` and `ITextCtl` state and
drawing: items, selection with the arrow keys, and `EVT_COMMAND` to the applet on select —
delivered after the current event, since the handler may release the very control that sent it.
LineZ, Tiny Bartender, Wild 8 Ball and SuperPages show their menus and go past them.

`machine/database.rs` implements `IDBMgr`/`IDatabase`/`IDBRecord`. On ARM an `AEEDBField` is
eight bytes — `int8` type, `int8` name, `uint16` length, pointer — with one-byte enums, unlike
the Windows simulator. Detonate, Dragon Island and The Flintstones create their score tables and
reach the title screen; Detonate used to stop at its own "Error accessing file".

Games can also be opened straight from a `.zip` (`archive.rs`): it is unpacked once under
`<data dir>/cache` and searched like a folder.

## Fourth sweep: bitmaps, raster operations and the zipped games

**56 games run and 44 complete the 300 frames** (from 48 and 36), with no title going backwards;
the four `.zip` titles (Pac-Man, Orcs & Elves 1 and 2, NFS Undercover) all run. Findings:

- **`AEE_RO_TRANSPARENT` is 7, not 6.** `AEERasterOp.h` has an `OLDMASK` between `NOT` and
  `MERGENOT` that is easy to miss; with 6, every transparent blit was opaque.
- **`IBITMAP_FillRect` only accepts `COPY` and `XOR`**; anything else is `EUNSUPPORTED` and draws
  nothing. Orcs & Elves fills the whole screen with `TRANSPARENT` and color 0 every frame, which
  painted it black (zeebx-emu met the same with Bejeweled Twist).
- **`IDISPLAY_CreateDIBitmap` takes a depth** (third argument). Games ask for 8 bits, then point
  `pBmp`/`pRGB` at their own indexed data and trust `nDepth` and `nPitch`; answering 16 bits
  turned every sprite into noise.
- **The screen as an `IDIB`.** Games `QueryInterface` the device bitmap for `AEECLSID_DIB` and
  write the frame themselves. The screen then has a DIB in guest memory synced like any other.
  Syncing a whole screen around every call was 4.5 ms per call; now conversions are skipped when
  the guest bytes have not changed, methods that never touch pixels skip the sync, and
  `GetPixel`/`SetPixels`/`DrawPixel` address the guest buffer directly (Pac-Man's splash fade
  went from minutes to under a second).
- **`MALLOC(n | ALLOC_NO_ZMEM)`** is valid: the flag only waives the zero fill. Read as size, it
  made NFS Undercover's first allocation a 2 GiB request.
- **`IFILEMGR_GetLastError` reports the last operation, success included.** NFS creates a file,
  reopens it and asks; a fixed "file not found" made it report a full file system.
- **Renamed packages.** Dumps rename `pac_man.bar` to `pac.bar` while the module still asks for
  the old name; a missing `.bar` falls back to the one named after the module, noted in the log.
  `.bar` files a few bytes short of their own table are padded instead of refused.
- `IUnzipAStream` (gzip, zlib or raw deflate) and a silent `IMedia` for the player classes
  (`AEECLSID_MULTIMEDIA + n`): Orcs & Elves creates one for its music and calls through it
  unchecked.

## Sound

`src/audio/` decodes and mixes; the library never opens a host device. `Machine::render_audio`
hands interleaved stereo samples to whoever asks: `brewx-headless --audio out.wav` renders in
step with the virtual clock, `brewx-qt` feeds the sound card through `cpal`.

- **Formats in `roms/`**, by games: standard MIDI in about 35, QCELP voice (`RIFF`/`QLCM`) in
  12, Yamaha SMAF (`MMMD`) in 11, Qualcomm CMX (`cmid`) in 6 including both Orcs & Elves, WAVE
  in 2. MIDI and WAVE are decoded, with zeebx-emu's synthesizer and parser (ported without its
  threaded path); the rest plays in silence for two seconds and is listed as missing.
- **`ISoundPlayer` and `IMedia` share one model** (`machine/media.rs`). `ISoundPlayer`'s input
  type is one byte (`SDT_FILE` 1, `SDT_BUFFER` 2), `Set` gives a buffer without a size — the
  container says it — and the callback gets `(pUser, 1, status, 0)` with 1 at start and 14 at
  the end (Tetris loops its music on 14). `IMedia` gets an `AEEMediaCmdNotify` written at
  delivery time.
- **The end of a sound follows the virtual clock**, not the mixer, so a game that waits for it
  gets it muted or headless. A game that only loops its music, with no timer of its own, is
  waiting for a key: `brewx-headless` stops there instead of replaying the song forever.
- **`GetDeviceInfoEx` item `0x18` is "silent mode"** (NFS logs it as `ANT_IsPhoneInSilentMode`),
  answered with 0. Unknown items still get `EUNSUPPORTED`, but with the buffer zeroed: Pac-Man
  ignores the result and read stack garbage as "silent".

With this, Street Fighter II, Detonate, Dragon Island, Jewel Quest, Quebra-Cabeça, Samurai and
Spider-Man play their MIDI music.

## Runtime log

`machine/journal.rs` is the journal a frontend can open while the game runs. Each line is
flushed as it is written, because the interesting line is the one right before a crash or a
wrong frame. It records:

- the game's own messages: `DBGPRINTF`, ARM semihosting and the missing resources;
- each unimplemented API method, once, with the frame it first appeared in;
- with a filter, the API calls whose name contains it (`IDisplay`, `IFileMgr`, `vsnprintf`).
  An empty filter (or `*`) traces every call.

`brewx-headless --log out.log [--trace IDisplay]` opens it for a script, and `BREWX_LOG` /
`BREWX_TRACE` do the same through the environment. The Qt interface has a **Log** button: it
asks for a filter (empty = every call) and writes to `<data dir>/logs/<game>-<seconds>.log`
while the game runs; Ctrl+L toggles the same thing. The header of the file names the build, the
module and the chosen BREW version and resolution.

One bug this log exposed: `AEEOldVaList` is `int **` on ARM. `vsnprintf` receives the address of
the `va_list` variable, not the argument area, so the first `%d` printed the stack pointer —
Orcs & Elves II showed `537919044` as health and armour. `Args::in_memory` now reads the pointer
inside the `va_list` before the words.

## Known gaps

- Slot order comes from SDK 4.0.2 (`zeebx-core`) and, for the interfaces it lacks, from
  `machine/legacy.rs`. A version-specific vtable that differs will show up as nonsense calls in
  the sweep.
- Of the legacy interfaces, the controls and the database have behaviour (below); the sound
  player, `ITAPI`, `INetMgr`, `ISocket` and `ISprite` are still vtables whose calls return 0.
- `IMenuCtl` draws in a look of its own, ignores `SetStyle`/`SetColors` and item images, and the
  list and icon view classes behave as a plain menu. `ITextCtl` shows text but takes no input.
- `IDBMgr` keeps its records in a format of ours (`<name>.brewxdb` in the data folder); a
  database shipped inside a package in a handset's format is not read.
- Extension modules (`dll_*`, imicro3d) are not loaded yet.
- Sound: no SMAF, CMX or QCP decoder yet, and `ISound` (tones, vibration) is not implemented.
- Unlimited War dies a frame after a key on its title screen, calling an `ISoundPlayer` through a
  null pointer of its own; it happened before the sound work too. Text uses a built-in 8x8 font; handset fonts (`IFont`) are not emulated, and some
  menus (Street Fighter II) come out without text. BCI images are not decoded.
- `zeebx-core` 0.1.1 `Heap::alloc` overflows on huge sizes; `malloc` guards it here.
