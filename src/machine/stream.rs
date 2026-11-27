//! `IMemAStream`: a stream over a buffer in guest memory. Games use it to feed image decoders
//! (`IIMAGE_SetStream`) with data they unpacked themselves.

use super::{Halt, Machine, SUCCESS};
use crate::cpu::{CpuBackend, CpuError};

/// Largest stream read in one go; bigger sizes are garbage.
const MAX_STREAM: u32 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct MemStream {
    buffer: u32,
    size: u32,
    pos: u32,
}

/// An `IUnzipAStream`: reads come out of `source` inflated.
#[derive(Debug, Default)]
pub(super) struct UnzipStream {
    source: u32,
    /// The whole inflated content, produced at the first read.
    data: Option<Vec<u8>>,
    pos: usize,
}

/// Inflates `packed`, which BREW accepts as gzip; zlib and bare deflate are tried after, since
/// packers were not consistent. `None` when it is none of them.
fn inflate(packed: &[u8]) -> Option<Vec<u8>> {
    use flate2::read::{DeflateDecoder, GzDecoder, ZlibDecoder};
    use std::io::Read;
    let limit = u64::from(MAX_STREAM);
    let mut out = Vec::new();
    let done = |n: std::io::Result<usize>, out: &Vec<u8>| n.is_ok() && !out.is_empty();
    let n = GzDecoder::new(packed).take(limit).read_to_end(&mut out);
    if done(n, &out) {
        return Some(out);
    }
    out.clear();
    let n = ZlibDecoder::new(packed).take(limit).read_to_end(&mut out);
    if done(n, &out) {
        return Some(out);
    }
    out.clear();
    let n = DeflateDecoder::new(packed)
        .take(limit)
        .read_to_end(&mut out);
    done(n, &out).then_some(out)
}

impl Machine {
    /// `IUnzipAStream`: `SetStream` names the compressed source, `Read` returns plain bytes.
    pub(super) fn unzip_method(&mut self, name: &str) -> Result<Option<u32>, Halt> {
        let this = self.arg(0)?;
        Ok(Some(match name {
            // void SetStream(IUnzipAStream *, IAStream *pSource)
            "SetStream" => {
                let source = self.arg(1)?;
                self.unzips.insert(
                    this,
                    UnzipStream {
                        source,
                        ..UnzipStream::default()
                    },
                );
                SUCCESS
            }
            "Read" => {
                let (dest, want) = (self.arg(1)?, self.arg(2)?.min(MAX_STREAM) as usize);
                let Some(source) = self.unzips.get(&this).map(|u| u.source) else {
                    return Ok(Some(0));
                };
                if self.unzips[&this].data.is_none() {
                    let packed = self.source_bytes(source)?;
                    let plain = inflate(&packed).unwrap_or_else(|| {
                        self.missing("IUnzipAStream: dados que não são gzip nem deflate".into());
                        Vec::new()
                    });
                    self.unzips.get_mut(&this).expect("checked above").data = Some(plain);
                }
                let stream = self.unzips.get_mut(&this).expect("checked above");
                let data = stream.data.as_deref().unwrap_or_default();
                let chunk = data[stream.pos..data.len().min(stream.pos + want)].to_vec();
                stream.pos += chunk.len();
                self.cpu.write_mem(dest, &chunk)?;
                chunk.len() as u32
            }
            // The data is all there at once, so it is always readable.
            "Readable" => {
                let (func, user) = (self.arg(1)?, self.arg(2)?);
                if func != 0 {
                    self.schedule(0, func, user);
                }
                SUCCESS
            }
            "Cancel" => SUCCESS,
            "Release" => {
                self.unzips.remove(&this);
                0
            }
            _ => return Ok(None),
        }))
    }

    /// Everything left to read in an `IAStream` of ours: a memory stream or an open file.
    fn source_bytes(&mut self, source: u32) -> Result<Vec<u8>, CpuError> {
        if self.streams.contains_key(&source) {
            return self.stream_bytes(source);
        }
        Ok(self.file_rest(source).unwrap_or_default())
    }

    pub(super) fn memstream_method(&mut self, name: &str) -> Result<Option<u32>, Halt> {
        let this = self.arg(0)?;
        Ok(Some(match name {
            // void Set(IMemAStream *, byte *pBuf, uint32 dwSize, uint32 dwOffset, boolean bSysMem)
            // void SetEx(IMemAStream *, byte *pBuf, uint32 dwSize, uint32 dwOffset,
            //            PFNNOTIFY pfnFree, void *pUser)
            "Set" | "SetEx" => {
                let (buffer, size, pos) =
                    (self.arg(1)?, self.arg(2)?.min(MAX_STREAM), self.arg(3)?);
                self.streams.insert(
                    this,
                    MemStream {
                        buffer,
                        size,
                        pos: pos.min(size),
                    },
                );
                SUCCESS
            }
            // int32 Read(IMemAStream *, void *pDest, uint32 nWant)
            "Read" => {
                let (dest, want) = (self.arg(1)?, self.arg(2)?);
                let Some(s) = self.streams.get(&this).copied() else {
                    return Ok(Some(0));
                };
                let n = want.min(s.size - s.pos);
                let mut buf = vec![0u8; n as usize];
                self.cpu.read_mem(s.buffer + s.pos, &mut buf)?;
                self.cpu.write_mem(dest, &buf)?;
                if let Some(s) = self.streams.get_mut(&this) {
                    s.pos += n;
                }
                n
            }
            // void Readable(IMemAStream *, PFNNOTIFY, void *): memory is always readable.
            "Readable" => {
                let (func, user) = (self.arg(1)?, self.arg(2)?);
                if func != 0 {
                    self.schedule(0, func, user);
                }
                SUCCESS
            }
            "Cancel" => SUCCESS,
            _ => return Ok(None),
        }))
    }

    /// The unread bytes of a memory stream, for decoders that take the whole stream.
    pub(super) fn stream_bytes(&self, stream: u32) -> Result<Vec<u8>, CpuError> {
        let Some(s) = self.streams.get(&stream) else {
            return Ok(Vec::new());
        };
        let mut buf = vec![0u8; (s.size - s.pos) as usize];
        self.cpu.read_mem(s.buffer + s.pos, &mut buf)?;
        Ok(buf)
    }
}
