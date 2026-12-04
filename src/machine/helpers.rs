//! The `AEEHelperFuncs` table: BREW's stdlib. Modules do not link libc; `MALLOC`, `STRCPY` and
//! friends are calls through this table. Dispatch is by name (from `zeebx-core`), so the slot
//! numbers live in one place.

use zeebx_core::brew::aee::Interface;
use zeebx_core::brew::cformat::{self, ArgSource};

use super::{Halt, Machine, SUCCESS};
use crate::cpu::{CpuBackend, CpuError};

/// Longest guest string read in one go: a missing terminator must not hang the host.
const MAX_STRING: u32 = 64 * 1024;
/// `REALLOC`'s flag for "do not zero the new part", in the size's top bit.
const ALLOC_NO_ZMEM: u32 = 0x8000_0000;
/// No guest buffer is larger than the heap; a bigger length is garbage from the game, and
/// honoring it would allocate gigabytes on the host.
const MAX_BLOCK: u32 = zeebx_core::layout::HEAP_MAX_SIZE as u32;
/// `aee_GetSeconds` counts from 1980-01-06 (GPS epoch); start the virtual clock in mid-2005,
/// when most of these titles shipped.
const EPOCH_SECONDS: u64 = 803_000_000;

impl Machine {
    pub(super) fn helper(&mut self, slot: u32) -> Result<Option<u32>, Halt> {
        let Some(name) = Interface::Helpers.method(slot) else {
            return Ok(None);
        };
        let a = |m: &Self, n| m.arg(n);
        let value = match name {
            "malloc" => {
                // `MALLOC(n | ALLOC_NO_ZMEM)` is valid too: the flag only waives the zero fill,
                // and read as part of the size it turned NFS Undercover's first allocation into
                // a 2 GiB request and a null pointer.
                let size = a(self, 0)? & !ALLOC_NO_ZMEM;
                self.malloc(size)?
            }
            "free" | "sysfree" => {
                let ptr = a(self, 0)?;
                if ptr != 0 {
                    self.heap.free(ptr);
                }
                SUCCESS
            }
            "realloc" => {
                // The top bit asks for no zero-fill; the size is the rest.
                let (ptr, size) = (a(self, 0)?, a(self, 1)? & !ALLOC_NO_ZMEM);
                self.realloc(ptr, size)?
            }
            "memmove" => {
                let (dst, src, n) = (a(self, 0)?, a(self, 1)?, len(a(self, 2)?)?);
                let mut buf = vec![0; n as usize];
                self.cpu.read_mem(src, &mut buf)?;
                self.cpu.write_mem(dst, &buf)?;
                dst
            }
            "memset" => {
                let (dst, c, n) = (a(self, 0)?, a(self, 1)?, len(a(self, 2)?)?);
                self.cpu.write_mem(dst, &vec![c as u8; n as usize])?;
                dst
            }
            "memcmp" => {
                let (x, y, n) = (a(self, 0)?, a(self, 1)?, len(a(self, 2)?)?);
                let (mut bx, mut by) = (vec![0; n as usize], vec![0; n as usize]);
                self.cpu.read_mem(x, &mut bx)?;
                self.cpu.read_mem(y, &mut by)?;
                ordering(bx.cmp(&by))
            }
            "memchr" => {
                let (s, c, n) = (a(self, 0)?, a(self, 1)?, len(a(self, 2)?)?);
                let mut buf = vec![0; n as usize];
                self.cpu.read_mem(s, &mut buf)?;
                buf.iter()
                    .position(|&b| b == c as u8)
                    .map_or(0, |i| s + i as u32)
            }
            "strlen" => {
                let s = a(self, 0)?;
                self.cstr(s)?.len() as u32
            }
            "strcpy" => {
                let (dst, src) = (a(self, 0)?, a(self, 1)?);
                let mut bytes = self.cstr(src)?;
                bytes.push(0);
                self.cpu.write_mem(dst, &bytes)?;
                dst
            }
            "strncpy" => {
                let (dst, src, n) = (a(self, 0)?, a(self, 1)?, len(a(self, 2)?)?);
                let mut bytes = self.cstr(src)?;
                bytes.resize(n as usize, 0);
                self.cpu.write_mem(dst, &bytes)?;
                dst
            }
            "strcat" => {
                let (dst, src) = (a(self, 0)?, a(self, 1)?);
                let end = dst + self.cstr(dst)?.len() as u32;
                let mut bytes = self.cstr(src)?;
                bytes.push(0);
                self.cpu.write_mem(end, &bytes)?;
                dst
            }
            "strcmp" | "stricmp" => {
                let (x, y) = (self.cstr(a(self, 0)?)?, self.cstr(a(self, 1)?)?);
                compare(&x, &y, name == "stricmp")
            }
            "strncmp" | "strnicmp" => {
                let n = a(self, 2)? as usize;
                let (mut x, mut y) = (self.cstr(a(self, 0)?)?, self.cstr(a(self, 1)?)?);
                x.truncate(n);
                y.truncate(n);
                compare(&x, &y, name == "strnicmp")
            }
            "strchr" | "strrchr" => {
                let (s, c) = (a(self, 0)?, a(self, 1)? as u8);
                let mut bytes = self.cstr(s)?;
                // The terminator itself can be searched for.
                bytes.push(0);
                let found = if name == "strchr" {
                    bytes.iter().position(|&b| b == c)
                } else {
                    bytes.iter().rposition(|&b| b == c)
                };
                found.map_or(0, |i| s + i as u32)
            }
            "strstr" => {
                let (s, needle) = (a(self, 0)?, a(self, 1)?);
                let (hay, needle) = (self.cstr(s)?, self.cstr(needle)?);
                if needle.is_empty() {
                    s
                } else {
                    hay.windows(needle.len())
                        .position(|w| w == needle.as_slice())
                        .map_or(0, |i| s + i as u32)
                }
            }
            "atoi" => {
                let text = String::from_utf8_lossy(&self.cstr(a(self, 0)?)?).into_owned();
                atoi(&text) as u32
            }
            "wstrlen" => {
                let s = a(self, 0)?;
                self.wstr(s)?.len() as u32
            }
            "wstrcpy" => {
                let (dst, src) = (a(self, 0)?, a(self, 1)?);
                let mut units = self.wstr(src)?;
                units.push(0);
                let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
                self.cpu.write_mem(dst, &bytes)?;
                dst
            }
            "wstrcat" => {
                let (dst, src) = (a(self, 0)?, a(self, 1)?);
                let end = dst + 2 * self.wstr(dst)?.len() as u32;
                let units = self.wstr(src)?;
                self.write_wstr(end, &units)?;
                dst
            }
            "wstrcmp" | "wstricmp" | "wstrncmp" | "wstrnicmp" => {
                let (mut x, mut y) = (self.wstr(a(self, 0)?)?, self.wstr(a(self, 1)?)?);
                if matches!(name, "wstrncmp" | "wstrnicmp") {
                    let n = a(self, 2)? as usize;
                    x.truncate(n);
                    y.truncate(n);
                }
                if matches!(name, "wstricmp" | "wstrnicmp") {
                    x.iter_mut().chain(&mut y).for_each(|u| *u = wide_lower(*u));
                }
                ordering(x.cmp(&y))
            }
            "wstrchr" | "wstrrchr" => {
                let (s, c) = (a(self, 0)?, a(self, 1)? as u16);
                let units = self.wstr(s)?;
                let found = if name == "wstrchr" {
                    units.iter().position(|&u| u == c)
                } else {
                    units.iter().rposition(|&u| u == c)
                };
                found.map_or(0, |i| s + 2 * i as u32)
            }
            "wstrlower" | "wstrupper" => {
                let s = a(self, 0)?;
                let mut units = self.wstr(s)?;
                for u in &mut units {
                    *u = if name == "wstrlower" {
                        wide_lower(*u)
                    } else {
                        wide_upper(*u)
                    };
                }
                self.write_wstr(s, &units)?;
                SUCCESS
            }
            // The size in bytes, terminator included.
            "wstrsize" => 2 * (self.wstr(a(self, 0)?)?.len() as u32 + 1),
            "wstrdup" => {
                let units = self.wstr(a(self, 0)?)?;
                let copy = self.malloc(2 * (units.len() as u32 + 1))?;
                if copy != 0 {
                    self.write_wstr(copy, &units)?;
                }
                copy
            }
            "strdup" => {
                let src = a(self, 0)?;
                if src == 0 {
                    0
                } else {
                    let bytes = self.cstr(src)?;
                    // Zeroed by `malloc`, so the terminator is already there.
                    let copy = self.malloc(bytes.len() as u32 + 1)?;
                    if copy != 0 {
                        self.cpu.write_mem(copy, &bytes)?;
                    }
                    copy
                }
            }
            "strlower" | "strupper" => {
                let s = a(self, 0)?;
                let mut bytes = self.cstr(s)?;
                if name == "strlower" {
                    bytes.make_ascii_lowercase();
                } else {
                    bytes.make_ascii_uppercase();
                }
                self.cpu.write_mem(s, &bytes)?;
                s
            }
            "stristr" => {
                let s = a(self, 0)?;
                let hay = self.cstr(s)?.to_ascii_lowercase();
                let needle = self.cstr(a(self, 1)?)?.to_ascii_lowercase();
                if needle.is_empty() {
                    s
                } else {
                    hay.windows(needle.len())
                        .position(|w| w == needle.as_slice())
                        .map_or(0, |i| s + i as u32)
                }
            }
            // boolean STRBEGINS(const char *prefix, const char *s); STRENDS takes the suffix.
            "strbegins" | "strends" => {
                let (part, s) = (self.cstr(a(self, 0)?)?, self.cstr(a(self, 1)?)?);
                u32::from(if name == "strbegins" {
                    s.starts_with(&part)
                } else {
                    s.ends_with(&part)
                })
            }
            // size_t STRLCPY(char *dst, const char *src, size_t size): always terminates, and
            // returns the length it tried to build.
            "strlcpy" | "strlcat" => {
                let (dst, size) = (a(self, 0)?, a(self, 2)? as usize);
                let src = self.cstr(a(self, 1)?)?;
                let mut out = if name == "strlcat" {
                    self.cstr(dst)?
                } else {
                    Vec::new()
                };
                out.extend_from_slice(&src);
                let wanted = out.len() as u32;
                if size > 0 {
                    out.truncate(size - 1);
                    out.push(0);
                    self.cpu.write_mem(dst, &out)?;
                }
                wanted
            }
            "wstrlcpy" | "wstrlcat" => {
                let (dst, size) = (a(self, 0)?, a(self, 2)? as usize);
                let src = self.wstr(a(self, 1)?)?;
                let mut out = if name == "wstrlcat" {
                    self.wstr(dst)?
                } else {
                    Vec::new()
                };
                out.extend_from_slice(&src);
                let wanted = out.len() as u32;
                if size > 0 {
                    out.truncate(size - 1);
                    self.write_wstr(dst, &out)?;
                }
                wanted
            }
            // uint32 STRTOUL(const char *s, char **end, int base)
            "strtoul" => {
                let (s, end, base) = (a(self, 0)?, a(self, 1)?, a(self, 2)?);
                let (value, used) = strtoul(&self.cstr(s)?, base);
                self.write_out(end, s + used as u32)?;
                value
            }
            "swapl" => a(self, 0)?.swap_bytes(),
            "swaps" => u32::from((a(self, 0)? as u16).swap_bytes()),
            // uint32 GETRAMFREE(uint32 *pdwTotal, uint32 *pdwLargest)
            "GetRAMFree" => {
                let (total, largest) = (a(self, 0)?, a(self, 1)?);
                let size = self.config.heap_size as u32;
                self.write_out(total, size)?;
                self.write_out(largest, self.heap.largest_block())?;
                // What one allocation can get: games ask for this much right away (zeebx-emu).
                self.heap.largest_block()
            }
            // uint32 GETFSFREE(uint32 *pdwTotal)
            "GetFSFree" => {
                self.write_out(a(self, 0)?, 2 * super::files::FREE_SPACE)?;
                super::files::FREE_SPACE
            }
            // void *DBGHEAPMARK(void *p, const char *file, int line): tags a block for the
            // leak report of a real handset, and hands the block back.
            "dbgheapmark" => a(self, 0)?,
            // int32 LOCALTIMEOFFSET(boolean *pbDaylightSavings): the virtual handset is on UTC.
            "aee_LocalTimeOffset" => {
                let daylight = a(self, 0)?;
                if daylight != 0 {
                    self.cpu.write_mem(daylight, &[0])?;
                }
                0
            }
            "sprintf" | "snprintf" | "vsprintf" | "vsnprintf" => {
                let buf = a(self, 0)?;
                let (cap, fmt_at) = match name {
                    "snprintf" | "vsnprintf" => (Some(a(self, 1)? as usize), 2),
                    _ => (None, 1),
                };
                let fmt = String::from_utf8_lossy(&self.cstr(a(self, fmt_at)?)?).into_owned();
                let text = if name.starts_with('v') {
                    let list = a(self, fmt_at + 1)?;
                    cformat::format(&fmt, &mut Args::in_memory(self, list))
                } else {
                    cformat::format(&fmt, &mut Args::new(self, fmt_at + 1))
                };
                let mut bytes = text.into_bytes();
                let len = bytes.len() as u32;
                if let Some(cap) = cap {
                    bytes.truncate(cap.saturating_sub(1));
                }
                if buf != 0 && cap != Some(0) {
                    bytes.push(0);
                    self.cpu.write_mem(buf, &bytes)?;
                }
                len
            }
            "dbgprintf" => {
                let fmt = String::from_utf8_lossy(&self.cstr(a(self, 0)?)?).into_owned();
                let text = cformat::format(&fmt, &mut Args::new(self, 1));
                self.log(text.trim_end().to_owned());
                SUCCESS
            }
            // void *SetupNativeImage(AEECLSID cls, void *pBuffer, AEEImageInfo *pii,
            //                        boolean *pbRealloc): what `CONVERTBMP` calls.
            "SetupNativeImage" => {
                let (buffer, info, realloc) = (a(self, 1)?, a(self, 2)?, a(self, 3)?);
                self.setup_native_image(buffer, info, realloc)?
            }
            // char *WSTRTOSTR(const AECHAR *src, char *dst, int nSize)
            "wstrtostr" => {
                let (src, dst, size) = (a(self, 0)?, a(self, 1)?, a(self, 2)? as usize);
                if dst != 0 && size > 0 {
                    let mut bytes: Vec<u8> = self
                        .wstr(src)?
                        .iter()
                        .map(|&u| u8::try_from(u).unwrap_or(b'?'))
                        .take(size - 1)
                        .collect();
                    bytes.push(0);
                    self.cpu.write_mem(dst, &bytes)?;
                }
                dst
            }
            // AECHAR *STRTOWSTR(const char *src, AECHAR *dst, int nSizeBytes)
            "strtowstr" => {
                let (src, dst, size) = (a(self, 0)?, a(self, 1)?, a(self, 2)? as usize);
                if dst != 0 && size >= 2 {
                    let mut bytes: Vec<u8> = self
                        .cstr(src)?
                        .iter()
                        .take(size / 2 - 1)
                        .flat_map(|&b| u16::from(b).to_le_bytes())
                        .collect();
                    bytes.extend([0, 0]);
                    self.cpu.write_mem(dst, &bytes)?;
                }
                dst
            }
            "GetAEEVersion" => self.aee_version(a(self, 0)?, a(self, 1)?)?,
            // Games call this from inside their own constructor, after `AEEApplet_New` stored
            // the pointer through the `ppObj` of `IModule_CreateInstance`: until that call
            // returns, the applet is whatever is there (as zeebx-emu found).
            "GetAppInstance" => match self.applet {
                0 => self.cpu.read_u32(self.out_applet)?,
                applet => applet,
            },
            "aee_GetTimeMS" | "aee_GetUpTimeMS" => self.now_ms() as u32,
            "aee_GetSeconds" => (EPOCH_SECONDS + self.now_ms() / 1000) as u32,
            "aee_GetRand" => {
                let (dst, n) = (a(self, 0)?, len(a(self, 1)?)?);
                // Deterministic on purpose: same run, same "random" numbers.
                let mut state = self.cpu.instructions() as u32 | 1;
                let bytes: Vec<u8> = (0..n)
                    .map(|_| {
                        state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                        (state >> 16) as u8
                    })
                    .collect();
                self.cpu.write_mem(dst, &bytes)?;
                SUCCESS
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    /// Decodes a Windows BMP in guest memory into a native bitmap and returns its handle.
    fn setup_native_image(&mut self, buffer: u32, info: u32, realloc: u32) -> Result<u32, Halt> {
        if realloc != 0 {
            // The result lives in an allocation of ours, which is what this flag reports.
            self.cpu.write_mem(realloc, &[1])?;
        }
        let Some(image) = self
            .guest_bmp(buffer)?
            .and_then(|b| crate::video::Image::decode(&b))
        else {
            return Ok(0);
        };
        let handle = self.new_object(Interface::Bitmap)?;
        if info != 0 {
            // AEEImageInfo: cx, cy, nColors, bAnimated, cxFrame.
            let (cx, cy) = (image.width as u16, image.height as u16);
            let mut b = [0u8; 10];
            b[0..2].copy_from_slice(&cx.to_le_bytes());
            b[2..4].copy_from_slice(&cy.to_le_bytes());
            b[8..10].copy_from_slice(&cx.to_le_bytes());
            self.cpu.write_mem(info, &b)?;
        }
        self.bitmaps.insert(handle, image);
        Ok(handle)
    }

    /// `IHeap`: the same heap as `MALLOC`, as an object. Games built against the first SDKs go
    /// through it, and ask `CheckAvail` before allocating anything large.
    pub(super) fn heap_method(&mut self, name: &str) -> Result<Option<u32>, Halt> {
        Ok(Some(match name {
            "Malloc" => {
                let size = self.arg(1)?;
                self.malloc(size)?
            }
            "Realloc" => {
                let (ptr, size) = (self.arg(1)?, self.arg(2)? & !ALLOC_NO_ZMEM);
                self.realloc(ptr, size)?
            }
            "Free" => {
                let ptr = self.arg(1)?;
                if ptr != 0 {
                    self.heap.free(ptr);
                }
                SUCCESS
            }
            "StrDup" => {
                let bytes = self.cstr(self.arg(1)?)?;
                let copy = self.malloc(bytes.len() as u32 + 1)?;
                if copy != 0 {
                    self.cpu.write_mem(copy, &bytes)?;
                }
                copy
            }
            // boolean CheckAvail(IHeap *, uint32 dwSize)
            "CheckAvail" => u32::from(self.arg(1)? <= self.heap.largest_block()),
            // uint32 GetMemStats(IHeap *): bytes in use.
            "GetMemStats" => self.heap.used(),
            _ => return Ok(None),
        }))
    }

    /// `MALLOC` returns zeroed memory on every BREW version.
    fn malloc(&mut self, size: u32) -> Result<u32, CpuError> {
        // Checked here because `Heap::alloc` rounds up without overflow checks (zeebx-core 0.1.1).
        if size > MAX_BLOCK {
            return Ok(0);
        }
        let Some(ptr) = self.heap.alloc(size) else {
            return Ok(0);
        };
        self.cpu.write_mem(ptr, &vec![0; size as usize])?;
        Ok(ptr)
    }

    fn realloc(&mut self, ptr: u32, size: u32) -> Result<u32, CpuError> {
        if ptr == 0 {
            return self.malloc(size);
        }
        if size == 0 {
            self.heap.free(ptr);
            return Ok(0);
        }
        let old = self.heap.size_of(ptr).unwrap_or(0);
        let new = self.malloc(size)?;
        if new != 0 {
            let mut buf = vec![0; old.min(size) as usize];
            self.cpu.read_mem(ptr, &mut buf)?;
            self.cpu.write_mem(new, &buf)?;
            self.heap.free(ptr);
        }
        Ok(new)
    }

    /// `uint32 GETAEEVERSION(byte *pszFormatted, int nSize, int nFlags)`: the version packed as
    /// `major.minor.sub.build` in one byte each, and optionally as text.
    ///
    /// It is the one place where the selected version reaches the game directly.
    fn aee_version(&mut self, buf: u32, size: u32) -> Result<u32, CpuError> {
        let (major, minor) = (self.config.version.major(), self.config.version.minor());
        if buf != 0 && size > 0 {
            let mut text = format!("{major}.{minor}.0.0").into_bytes();
            text.truncate(size as usize - 1);
            text.push(0);
            self.cpu.write_mem(buf, &text)?;
        }
        Ok(u32::from(major) << 24 | u32::from(minor) << 16)
    }

    pub(super) fn cstr(&self, addr: u32) -> Result<Vec<u8>, CpuError> {
        let mut out = Vec::new();
        let mut byte = [0u8; 1];
        for offset in 0..MAX_STRING {
            self.cpu.read_mem(addr.wrapping_add(offset), &mut byte)?;
            if byte[0] == 0 {
                break;
            }
            out.push(byte[0]);
        }
        Ok(out)
    }

    /// Writes `units` and the terminator.
    fn write_wstr(&mut self, addr: u32, units: &[u16]) -> Result<(), CpuError> {
        let bytes: Vec<u8> = units
            .iter()
            .chain(&[0])
            .flat_map(|u| u.to_le_bytes())
            .collect();
        self.cpu.write_mem(addr, &bytes)
    }

    pub(super) fn wstr(&self, addr: u32) -> Result<Vec<u16>, CpuError> {
        let mut out = Vec::new();
        let mut unit = [0u8; 2];
        for offset in 0..MAX_STRING {
            self.cpu
                .read_mem(addr.wrapping_add(offset * 2), &mut unit)?;
            let u = u16::from_le_bytes(unit);
            if u == 0 {
                break;
            }
            out.push(u);
        }
        Ok(out)
    }
}

/// Variadic arguments of the current call, starting at argument `next`.
struct Args<'m> {
    machine: &'m Machine,
    next: usize,
    /// A `va_list`: the words come from here instead of the call's own arguments.
    list: Option<u32>,
}

impl<'m> Args<'m> {
    fn new(machine: &'m Machine, next: usize) -> Self {
        Self {
            machine,
            next,
            list: None,
        }
    }

    fn in_memory(machine: &'m Machine, list: u32) -> Self {
        // `AEEOldVaList` is `int **` on ARM: what `vsnprintf` receives is the address of the
        // `va_list` variable, and its first word points at the argument area. Reading `list`
        // itself hands `%d` the stack pointer — that is the nine-digit number Orcs & Elves 2
        // showed as health and armour.
        let args = machine.cpu.read_u32(list).unwrap_or(list);
        Self {
            machine,
            next: 0,
            list: Some(args),
        }
    }
}

impl ArgSource for Args<'_> {
    fn next_word(&mut self) -> u32 {
        let word = match self.list {
            Some(list) => self.machine.cpu.read_u32(list + 4 * self.next as u32).ok(),
            None => self.machine.arg(self.next).ok(),
        };
        self.next += 1;
        word.unwrap_or(0)
    }

    fn read_cstring(&mut self, addr: u32) -> String {
        // Handset text is Latin-1 more often than UTF-8; each byte maps to one char.
        self.machine
            .cstr(addr)
            .map(|b| b.iter().map(|&c| c as char).collect())
            .unwrap_or_default()
    }

    fn read_wide_string(&mut self, addr: u32) -> String {
        self.machine
            .wstr(addr)
            .map(|u| String::from_utf16_lossy(&u))
            .unwrap_or_default()
    }
}

fn len(n: u32) -> Result<u32, Halt> {
    if n > MAX_BLOCK {
        return Err(Halt::Fault(format!("tamanho de bloco absurdo: {n:#x}")));
    }
    Ok(n)
}

fn ordering(o: std::cmp::Ordering) -> u32 {
    o as i32 as u32
}

fn compare(x: &[u8], y: &[u8], ignore_case: bool) -> u32 {
    if ignore_case {
        ordering(x.to_ascii_lowercase().cmp(&y.to_ascii_lowercase()))
    } else {
        ordering(x.cmp(y))
    }
}

/// AECHAR case mapping: handset text is Latin-1 in 16 bits, so ASCII and the accented block.
fn wide_lower(u: u16) -> u16 {
    match u {
        0x41..=0x5a | 0xc0..=0xd6 | 0xd8..=0xde => u + 0x20,
        _ => u,
    }
}

fn wide_upper(u: u16) -> u16 {
    match u {
        0x61..=0x7a | 0xe0..=0xf6 | 0xf8..=0xfe => u - 0x20,
        _ => u,
    }
}

/// C's `strtoul`: the value and how many bytes of `text` it consumed. Base 0 reads the prefix.
fn strtoul(text: &[u8], base: u32) -> (u32, usize) {
    let mut i = text.iter().take_while(|b| b.is_ascii_whitespace()).count();
    let negative = text.get(i) == Some(&b'-');
    if matches!(text.get(i), Some(b'+' | b'-')) {
        i += 1;
    }
    let hex_prefix = text.get(i) == Some(&b'0')
        && matches!(text.get(i + 1), Some(b'x' | b'X'))
        && text.get(i + 2).is_some_and(u8::is_ascii_hexdigit);
    let base = match base {
        0 if hex_prefix => 16,
        0 if text.get(i) == Some(&b'0') => 8,
        0 => 10,
        2..=36 => base,
        _ => return (0, 0),
    };
    if base == 16 && hex_prefix {
        i += 2;
    }
    let start = i;
    let mut value = 0u32;
    while let Some(d) = text.get(i).and_then(|&b| (b as char).to_digit(base)) {
        value = value.wrapping_mul(base).wrapping_add(d);
        i += 1;
    }
    if i == start {
        return (0, 0);
    }
    (
        if negative {
            value.wrapping_neg()
        } else {
            value
        },
        i,
    )
}

fn atoi(text: &str) -> i32 {
    let t = text.trim_start();
    let (sign, digits) = match t.as_bytes().first() {
        Some(b'-') => (-1, &t[1..]),
        Some(b'+') => (1, &t[1..]),
        _ => (1, t),
    };
    let n = digits
        .bytes()
        .take_while(u8::is_ascii_digit)
        .fold(0i32, |acc, d| {
            acc.wrapping_mul(10).wrapping_add(i32::from(d - b'0'))
        });
    sign * n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atoi_like_c() {
        assert_eq!(atoi("  -42abc"), -42);
        assert_eq!(atoi("+7"), 7);
        assert_eq!(atoi("x1"), 0);
    }

    #[test]
    fn strtoul_like_c() {
        assert_eq!(strtoul(b"  0x1Fz", 0), (0x1f, 6));
        assert_eq!(strtoul(b"017", 0), (15, 3));
        assert_eq!(strtoul(b"42abc", 10), (42, 2));
        assert_eq!(strtoul(b"ff", 16), (255, 2));
        assert_eq!(strtoul(b"x", 10), (0, 0));
    }

    #[test]
    fn wide_case_covers_latin1() {
        assert_eq!(wide_lower(u16::from(b'A')), u16::from(b'a'));
        assert_eq!(wide_upper(0xe7), 0xc7);
        assert_eq!(wide_lower(0xd7), 0xd7);
    }

    #[test]
    fn comparisons_return_c_signs() {
        assert_eq!(compare(b"abc", b"abd", false) as i32, -1);
        assert_eq!(compare(b"ABC", b"abc", true), 0);
        assert_eq!(compare(b"b", b"a", false), 1);
    }

    /// `AEEOldVaList` is `int **`: `vsnprintf` gets the address of the `va_list` variable, and
    /// its first word points at the arguments. Reading the first word as the argument printed
    /// the stack pointer — the nine-digit health in Orcs & Elves II.
    #[test]
    fn a_va_list_is_dereferenced_before_the_arguments() {
        let mut code = 0xeaff_fffeu32.to_le_bytes().to_vec();
        code.resize(0x100, 0);
        let image = zeebx_core::formats::modfile::ModImage::parse(code).unwrap();
        let loaded =
            crate::loader::load(&image, 0x10000, zeebx_core::layout::HELPER_VERSION).unwrap();
        let config = super::super::MachineConfig {
            version: crate::version::BrewVersion::V3_1,
            resolution: crate::display::Resolution::new(176, 220),
            heap_size: zeebx_core::layout::DEFAULT_HEAP_SIZE,
            app_dir: std::env::temp_dir(),
            module_name: "teste".into(),
            data_dir: std::env::temp_dir().join("brewx-va-list"),
        };
        let mut machine = Machine::new(&loaded, config).unwrap();

        let list = 0x1000_0100; // the `va_list` variable: one pointer, to the arguments
        let args = 0x1000_0200;
        machine.cpu.write_u32(list, args).unwrap();
        machine.cpu.write_u32(args, 42).unwrap();
        machine.cpu.write_u32(args + 4, 7).unwrap();

        let mut source = Args::in_memory(&machine, list);
        assert_eq!(
            cformat::format("%d %d", &mut source),
            "42 7",
            "the words come from the area the va_list points at"
        );
    }
}
