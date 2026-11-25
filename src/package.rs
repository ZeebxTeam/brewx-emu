//! Finds the BREW applications under a path: the `.mod`, the `.mif` that describes it and the
//! `.bar` files.
//!
//! Two folder layouts coexist in dumps:
//!
//! ```text
//! Legacy (flat)                Modern (BREW 3.x handsets)
//! brew/game.mif                brew/mif/12345.mif
//! brew/game/game.mod           brew/mod/12345/game.mod
//! brew/game/game.bar           brew/mod/12345/game.bar
//! ```
//!
//! Legacy is what 1.x/2.x handsets used, and also how archives pack games of any version.
//!
//! A `.zip` holding either layout counts as a folder: it is unpacked into the cache
//! ([`crate::archive`]) and searched there.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Maximum folder scan depth; whole-handset dumps rarely go past 4.
const MAX_DEPTH: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// `.mif` next to the module folder, with the same name.
    Legacy,
    /// `mif/<id>.mif` and `mod/<id>/`.
    Modern,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// Name of the module folder (the numeric ID in the modern layout).
    pub name: String,
    pub module: PathBuf,
    pub mif: Option<PathBuf>,
    pub resources: Vec<PathBuf>,
    /// `None` when the `.mif` was found in neither layout.
    pub layout: Option<Layout>,
}

/// The packages at `path`, which may be a `.mod`, a `.mif`, a `.zip` or a folder.
pub fn discover(path: &Path) -> io::Result<Vec<Package>> {
    discover_with_cache(path, &crate::archive::default_cache_dir())
}

/// [`discover`], unpacking archives under `cache`.
pub fn discover_with_cache(path: &Path, cache: &Path) -> io::Result<Vec<Package>> {
    if path.is_dir() {
        let mut modules = Vec::new();
        collect_modules(path, 0, cache, &mut modules)?;
        modules.sort();
        return Ok(modules.iter().map(|m| from_module(m)).collect());
    }
    match extension(path).as_deref() {
        Some("mod") => Ok(vec![from_module(path)]),
        Some("mif") => Ok(module_for_mif(path)
            .map(|m| from_module(&m))
            .into_iter()
            .collect()),
        Some("zip") => discover_with_cache(&crate::archive::extract(path, cache)?, cache),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{} não é .mod, .mif, .zip nem pasta", path.display()),
        )),
    }
}

fn collect_modules(
    dir: &Path,
    depth: usize,
    cache: &Path,
    out: &mut Vec<PathBuf>,
) -> io::Result<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_modules(&path, depth + 1, cache, out)?;
        } else if extension(&path).as_deref() == Some("mod") {
            out.push(path);
        } else if extension(&path).as_deref() == Some("zip") && !path.with_extension("").is_dir() {
            // An archive already unpacked next to itself would list the game twice. One that
            // does not open is not a reason to hide the rest of the folder.
            if let Ok(unpacked) = crate::archive::extract(&path, cache) {
                collect_modules(&unpacked, depth + 1, cache, out)?;
            }
        }
    }
    Ok(())
}

fn from_module(module: &Path) -> Package {
    let dir = module.parent().unwrap_or(Path::new("."));
    let name = file_name(dir)
        .or_else(|| module.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let parent = dir.parent();

    let modern = parent
        .filter(|p| file_name(p).is_some_and(|n| n.eq_ignore_ascii_case("mod")))
        .and_then(|p| p.parent())
        .and_then(|root| find_ci(root, "mif"))
        .and_then(|mif_dir| find_ci(&mif_dir, &format!("{name}.mif")));
    let legacy = || parent.and_then(|p| find_ci(p, &format!("{name}.mif")));
    let loose = || files_with_ext(dir, "mif").into_iter().next();

    let (mif, layout) = if let Some(m) = modern {
        (Some(m), Some(Layout::Modern))
    } else if let Some(m) = legacy() {
        (Some(m), Some(Layout::Legacy))
    } else {
        (loose(), None)
    };

    Package {
        name,
        module: module.to_path_buf(),
        mif,
        resources: files_with_ext(dir, "bar"),
        layout,
    }
}

/// The reverse lookup: from the `.mif` to the `.mod` it describes.
fn module_for_mif(mif: &Path) -> Option<PathBuf> {
    let stem = mif.file_stem()?.to_string_lossy().into_owned();
    let dir = mif.parent()?;
    let module_dir = if file_name(dir).is_some_and(|n| n.eq_ignore_ascii_case("mif")) {
        find_ci(&find_ci(dir.parent()?, "mod")?, &stem)?
    } else {
        find_ci(dir, &stem)?
    };
    files_with_ext(&module_dir, "mod").into_iter().next()
}

fn extension(path: &Path) -> Option<String> {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
}

fn file_name(path: &Path) -> Option<String> {
    path.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// Dumps come from FAT, where `GAME.MIF` and `game.mif` are the same file; on Linux they are not.
fn find_ci(dir: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| file_name(p).is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

fn files_with_ext(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && extension(p).as_deref() == Some(ext))
        .collect();
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    #[test]
    fn finds_modern_layout() {
        let s = Scratch::new();
        s.file("brew/mif/12345.mif", b"");
        s.file("brew/mod/12345/jogo.mod", b"");
        s.file("brew/mod/12345/jogo.bar", b"");
        let found = discover(&s.path("brew")).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "12345");
        assert_eq!(found[0].layout, Some(Layout::Modern));
        assert_eq!(found[0].mif, Some(s.path("brew/mif/12345.mif")));
        assert_eq!(found[0].resources, vec![s.path("brew/mod/12345/jogo.bar")]);
    }

    #[test]
    fn finds_legacy_layout_case_insensitive() {
        let s = Scratch::new();
        s.file("brew/JOGO.MIF", b"");
        s.file("brew/jogo/jogo.mod", b"");
        let found = discover(&s.path("brew/jogo/jogo.mod")).unwrap();
        assert_eq!(found[0].layout, Some(Layout::Legacy));
        assert_eq!(found[0].mif, Some(s.path("brew/JOGO.MIF")));
    }

    #[test]
    fn mif_leads_back_to_module() {
        let s = Scratch::new();
        s.file("brew/mif/7.mif", b"");
        s.file("brew/mod/7/a.mod", b"");
        let found = discover(&s.path("brew/mif/7.mif")).unwrap();
        assert_eq!(found[0].module, s.path("brew/mod/7/a.mod"));
    }

    #[test]
    fn zip_is_searched_like_a_folder() {
        use crate::archive::tests::zip_with;
        let s = Scratch::new();
        let files: [(&str, &[u8]); 2] = [("mif/9.mif", b""), ("mod/9/jogo.mod", b"")];
        zip_with(&s.file("roms/Jogo (Brew).zip", b""), &files);
        // Already unpacked by hand next to the archive: only the folder counts.
        zip_with(&s.file("roms/Outro.zip", b""), &files);
        s.file("roms/Outro/mif/9.mif", b"");
        s.file("roms/Outro/mod/9/jogo.mod", b"");
        s.file("roms/quebrado.zip", b"lixo");

        let cache = s.path("cache");
        let found = discover_with_cache(&s.path("roms"), &cache).unwrap();
        assert_eq!(found.len(), 2);
        let zipped = found.iter().find(|p| p.module.starts_with(&cache)).unwrap();
        assert_eq!(zipped.layout, Some(Layout::Modern));
        assert!(zipped.module.to_string_lossy().contains("Jogo (Brew)"));

        let direct = discover_with_cache(&s.path("roms/Jogo (Brew).zip"), &cache).unwrap();
        assert_eq!(direct, vec![zipped.clone()]);
    }

    #[test]
    fn loose_module_has_no_layout() {
        let s = Scratch::new();
        s.file("solto/a.mod", b"");
        s.file("solto/qualquer.mif", b"");
        let found = discover(&s.path("solto")).unwrap();
        assert_eq!(found[0].layout, None);
        assert_eq!(found[0].mif, Some(s.path("solto/qualquer.mif")));
    }
}
