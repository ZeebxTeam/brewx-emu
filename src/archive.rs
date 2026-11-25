//! Games packed as `.zip`: unpacked once into a cache folder, where the rest of the emulator
//! finds ordinary files. The archive itself is never modified.
//!
//! Only `.zip` is opened. `.rar` stays out on purpose: the UnRAR license is not GPL-compatible.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Marks a finished extraction: a folder without it was interrupted and is redone.
const COMPLETE: &str = ".brewx-complete";
/// Handset games are a few megabytes; an archive that unpacks past this is not one of them, or
/// is a decompression bomb.
const MAX_UNPACKED: u64 = 512 * 1024 * 1024;
const MAX_ENTRIES: usize = 20_000;

/// Where archives are unpacked by default.
pub fn default_cache_dir() -> PathBuf {
    crate::default_data_dir().join("cache")
}

/// Unpacks `zip` under `cache` and returns the folder with its contents, reusing an earlier
/// extraction of the same file.
///
/// The folder is named after the archive, inside one named after its identity (path, size and
/// modification time): a replaced archive gets a fresh extraction, and the title a frontend
/// shows for a `mif/` + `mod/` package is the archive's name.
pub fn extract(zip: &Path, cache: &Path) -> io::Result<PathBuf> {
    let meta = fs::metadata(zip)?;
    let mut hasher = DefaultHasher::new();
    zip.hash(&mut hasher);
    meta.len().hash(&mut hasher);
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos())
        .hash(&mut hasher);
    let stem = zip
        .file_stem()
        .map_or("game".into(), |s| s.to_string_lossy().into_owned());
    let slot = cache.join(format!("{:016x}", hasher.finish()));
    let dest = slot.join(stem);
    if slot.join(COMPLETE).is_file() {
        return Ok(dest);
    }
    let _ = fs::remove_dir_all(&slot);
    fs::create_dir_all(&dest)?;

    let invalid = |e: zip::result::ZipError| io::Error::new(io::ErrorKind::InvalidData, e);
    let mut archive = zip::ZipArchive::new(fs::File::open(zip)?).map_err(invalid)?;
    if archive.len() > MAX_ENTRIES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "arquivos demais no .zip",
        ));
    }
    let mut unpacked = 0u64;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(invalid)?;
        // `enclosed_name` refuses `..` and absolute paths: nothing lands outside `dest`.
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        let target = dest.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        // The declared size can lie; what counts is what actually comes out.
        let mut limited = io::Read::take(&mut entry, MAX_UNPACKED - unpacked + 1);
        unpacked += io::copy(&mut limited, &mut fs::File::create(&target)?)?;
        if unpacked > MAX_UNPACKED {
            let _ = fs::remove_dir_all(&slot);
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "o .zip descompacta para mais do que um jogo de celular ocupa",
            ));
        }
    }
    fs::write(slot.join(COMPLETE), b"")?;
    Ok(dest)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::scratch::Scratch;
    use std::io::Write;

    /// A `.zip` with the given files, stored and deflated alternately.
    pub(crate) fn zip_with(path: &Path, files: &[(&str, &[u8])]) {
        let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
        for (i, (name, data)) in files.iter().enumerate() {
            let method = if i % 2 == 0 {
                zip::CompressionMethod::Deflated
            } else {
                zip::CompressionMethod::Stored
            };
            let options = zip::write::SimpleFileOptions::default().compression_method(method);
            writer.start_file(*name, options).unwrap();
            writer.write_all(data).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn extracts_once_and_reuses() {
        let s = Scratch::new();
        let zip = s.path("Meu Jogo.zip");
        zip_with(
            &zip,
            &[("mif/a.mif", b"mif"), ("mod/a/a.mod", &[7u8; 4096])],
        );
        let cache = s.path("cache");
        let dest = extract(&zip, &cache).unwrap();
        assert_eq!(dest.file_name().unwrap(), "Meu Jogo");
        assert_eq!(fs::read(dest.join("mif/a.mif")).unwrap(), b"mif");
        assert_eq!(fs::read(dest.join("mod/a/a.mod")).unwrap(), [7u8; 4096]);

        // A second call must not unpack again: a file removed from the cache stays removed.
        fs::remove_file(dest.join("mif/a.mif")).unwrap();
        assert_eq!(extract(&zip, &cache).unwrap(), dest);
        assert!(!dest.join("mif/a.mif").exists());
    }

    #[test]
    fn not_a_zip_is_an_error() {
        let s = Scratch::new();
        let fake = s.file("falso.zip", b"isto nao e um zip");
        assert!(extract(&fake, &s.path("cache")).is_err());
    }
}
