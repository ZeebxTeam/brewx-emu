//! Guesses the BREW version and the screen resolution from a package, before the game runs.
//!
//! Every answer carries its confidence and the evidence behind it, so the user knows when it is
//! worth forcing a value by hand, and so the heuristics can be calibrated against the `roms/`
//! dumps. See `docs/detection.md`.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use zeebx_core::formats::miffile::{MifError, MifFile};
use zeebx_core::formats::modfile::ModImage;

use crate::display::{self, Resolution};
use crate::images;
use crate::package::{Layout, Package};
use crate::version::BrewVersion;

/// How many trailing path components count as the package's name: the `.mod` file, its folder
/// and the folder above it, which in archive dumps is the archive name (`GumBlox_240/`). Going
/// further up would read the user's own folders (`ssd500/`) as hints.
const NAME_COMPONENTS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Confidence {
    /// Nothing in the package pointed to a value: this is the default.
    Fallback,
    /// Indirect evidence (folder layout, images, a lone number in the name).
    Weak,
    /// Direct evidence (`WxH` in the name) or the user's choice.
    Strong,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection<T> {
    pub value: T,
    pub confidence: Confidence,
    /// Short sentences, in order, of what was seen in the package.
    pub evidence: Vec<String>,
}

pub fn version(pkg: &Package) -> Detection<BrewVersion> {
    let mut evidence = Vec::new();

    // Across the 87 packages in `roms/` the `.mif` header and index never vary, so neither
    // header decides anything yet. They stay as evidence for the next batch of dumps.
    if let Some(mif) = &pkg.mif {
        match fs::read(mif) {
            Ok(data) => evidence.push(match MifFile::parse(&data) {
                Ok(m) => format!(
                    ".mif no formato conhecido: {} applet(s), {} seção(ões)",
                    m.applets.len(),
                    m.sections.len()
                ),
                Err(MifError::BadMagic { found }) => {
                    format!(".mif com magic {found:#06x}, fora do formato conhecido")
                }
                Err(e) => format!(".mif ilegível: {e}"),
            }),
            Err(e) => evidence.push(format!(".mif não abriu: {e}")),
        }
    }
    if let Ok(data) = fs::read(&pkg.module) {
        evidence.push(match ModImage::parse(data) {
            Ok(m) => match crate::loader::required_helper_version(m.image()) {
                Some(v) => format!(
                    ".mod {:?}, {} bytes, exige AEESTDLIB_VER {v:#x}",
                    m.variant(),
                    m.image().len()
                ),
                None => format!(".mod {:?}, {} bytes", m.variant(), m.image().len()),
            },
            Err(e) => format!(".mod não reconhecido: {e:?}"),
        });
    }

    match pkg.layout {
        // Only a handset file system has `mif/` and `mod/`; nobody packs an archive that way.
        Some(Layout::Modern) => {
            evidence.push("pastas mif/ + mod/<id>/: layout do BREW 3.x".into());
            Detection {
                value: BrewVersion::V3_1,
                confidence: Confidence::Weak,
                evidence,
            }
        }
        // The flat layout is what 1.x/2.x handsets used, but also how archives pack any version:
        // Call of Duty: World at War, a 2008 BREW 3.x game, comes flat in `roms/`.
        Some(Layout::Legacy) => {
            evidence.push(
                ".mif ao lado da pasta do módulo: layout plano, comum a qualquer versão".into(),
            );
            fallback_version(evidence)
        }
        None => {
            evidence.push("layout de pastas desconhecido".into());
            fallback_version(evidence)
        }
    }
}

fn fallback_version(evidence: Vec<String>) -> Detection<BrewVersion> {
    Detection {
        value: BrewVersion::FALLBACK,
        confidence: Confidence::Fallback,
        evidence,
    }
}

pub fn resolution(pkg: &Package) -> Detection<Resolution> {
    let mut evidence = Vec::new();
    let names = name_text(&pkg.module);

    if let Some(found) = display::find_in_text(&names) {
        evidence.push(format!("{found} no nome do pacote"));
        return Detection {
            value: found,
            confidence: Confidence::Strong,
            evidence,
        };
    }

    let hint = display::find_hint(&names);
    if let Some(n) = hint {
        evidence.push(format!("número {n} no nome do pacote"));
    }

    // Splash and background art fill the screen; buttons and sprites match no preset and drop
    // out on their own. With a name hint, only screens that have that side count.
    let mut hits: HashMap<Resolution, usize> = HashMap::new();
    // Images exactly as wide as some screen, for when nothing fills one, and the widest piece of
    // art that is not a strip (animation frames side by side), which no screen can be narrower
    // than.
    let mut widths: HashMap<u32, usize> = HashMap::new();
    let mut widest = 0;
    let own_stem = pkg.module.file_stem().map(|s| s.to_ascii_lowercase());
    for path in pkg.resources.iter().chain([&pkg.module]) {
        let Ok(data) = fs::read(path) else { continue };
        let dims = images::sniff_dimensions(&data);
        // A resource file named after something else than the module that holds art larger
        // than a screen on both sides is a splash pack shipped for every handset: Namco's
        // carries the same logo from 384x400 down to 128x114, and that last one made Pac-Man
        // (240x320) a 128x128 game. The module's own `.bar` can hold art for several screens
        // too (Pac-Man Golf), and then each still counts.
        let shared = path.file_stem().map(|s| s.to_ascii_lowercase()) != own_stem;
        let pack_for = |screen: Resolution| {
            shared
                && dims
                    .iter()
                    .any(|&(w, h)| w > u32::from(screen.width) && h > u32::from(screen.height))
        };
        let mut is_pack = false;
        for &(w, h) in &dims {
            let screen =
                Resolution::screen_for_image(w, h).filter(|s| hint.is_none_or(|n| s.has_side(n)));
            match screen {
                Some(screen) if pack_for(screen) => is_pack = true,
                Some(screen) => *hits.entry(screen).or_default() += 1,
                None => {
                    if h * 8 >= w && Resolution::PRESETS.iter().any(|p| u32::from(p.width) == w) {
                        *widths.entry(w).or_default() += 1;
                    }
                }
            }
        }
        if is_pack {
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            evidence.push(format!("{file}: arte para várias telas, ignorada"));
        } else {
            let art = dims.iter().filter(|&&(w, h)| w <= 2 * h).map(|&(w, _)| w);
            widest = widest.max(art.max().unwrap_or(0));
        }
    }
    let best = hits
        .iter()
        .max_by_key(|&(r, &n)| (n, r.area()))
        .map(|(&r, &n)| (r, n));
    if let Some((r, n)) = best {
        evidence.push(format!(
            "{n} imagem(ns) de tela cheia para {r} nos recursos"
        ));
        return Detection {
            value: r,
            confidence: Confidence::Weak,
            evidence,
        };
    }

    // Title bars and backgrounds span the whole width even when nothing is full screen: two or
    // more images of a screen's exact width point at its usual screen.
    let best_width = widths
        .iter()
        .filter(|&(_, &n)| n >= 2)
        .filter(|&(&w, _)| widest <= w)
        .filter_map(|(&w, &n)| Some((Resolution::for_width(u16::try_from(w).ok()?)?, w, n)))
        .filter(|(r, ..)| hint.is_none_or(|n| r.has_side(n)))
        .max_by_key(|&(r, _, n)| (n, r.area()));
    if let Some((r, w, n)) = best_width {
        evidence.push(format!("{n} imagem(ns) com a largura de tela {w}"));
        return Detection {
            value: r,
            confidence: Confidence::Weak,
            evidence,
        };
    }

    if let Some(r) = hint.and_then(Resolution::for_hint) {
        return Detection {
            value: r,
            confidence: Confidence::Weak,
            evidence,
        };
    }

    evidence.push("nenhuma pista de tela no nome nem nas imagens".into());
    Detection {
        value: Resolution::FALLBACK,
        confidence: Confidence::Fallback,
        evidence,
    }
}

fn name_text(module: &Path) -> String {
    let parts: Vec<_> = module
        .components()
        .rev()
        .take(NAME_COMPONENTS)
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    parts.into_iter().rev().collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::images::tests::{bmp_header, png_header};
    use crate::package::discover;
    use crate::scratch::Scratch;

    fn single(s: &Scratch, rel: &str) -> Package {
        discover(&s.path(rel)).unwrap().remove(0)
    }

    #[test]
    fn modern_layout_means_brew3() {
        let s = Scratch::new();
        s.file("brew/mif/1.mif", b"");
        s.file("brew/mod/1/a.mod", b"");
        let d = version(&single(&s, "brew"));
        assert_eq!(
            (d.value, d.confidence),
            (BrewVersion::V3_1, Confidence::Weak)
        );
    }

    #[test]
    fn flat_layout_is_inconclusive() {
        let s = Scratch::new();
        s.file("brew/a.mif", b"");
        s.file("brew/a/a.mod", b"");
        let d = version(&single(&s, "brew"));
        assert_eq!(
            (d.value, d.confidence),
            (BrewVersion::FALLBACK, Confidence::Fallback)
        );
    }

    #[test]
    fn resolution_from_name_wins() {
        let s = Scratch::new();
        s.file("Game_240x320/a.mod", &png_header(176, 220));
        let d = resolution(&single(&s, "Game_240x320"));
        assert_eq!(
            (d.value, d.confidence),
            (Resolution::new(240, 320), Confidence::Strong)
        );
    }

    #[test]
    fn resolution_from_most_frequent_screen_image() {
        let s = Scratch::new();
        let mut bar = png_header(128, 160);
        bar.extend(bmp_header(176, 206)); // splash minus the annunciator bar
        bar.extend(png_header(176, 208));
        bar.extend(png_header(37, 12)); // a button, not a screen
        s.file("game/a.bar", &bar);
        s.file("game/a.mod", b"");
        let d = resolution(&single(&s, "game"));
        assert_eq!(
            (d.value, d.confidence),
            (Resolution::new(176, 208), Confidence::Weak)
        );
    }

    #[test]
    fn name_hint_filters_images_and_stands_alone() {
        let s = Scratch::new();
        // Leftover 176-wide art from another build must not beat the `240` in the name.
        s.file("Zuma240/z/a.bar", &png_header(176, 208));
        s.file("Zuma240/z/a.mod", b"");
        let d = resolution(&single(&s, "Zuma240"));
        assert_eq!(
            (d.value, d.confidence),
            (Resolution::new(240, 320), Confidence::Weak)
        );
    }

    #[test]
    fn only_the_last_path_components_are_names() {
        let s = Scratch::new();
        s.file("disk_240x320/x/y/game/a.mod", b"");
        let pkg = single(&s, "disk_240x320/x/y/game");
        assert_eq!(resolution(&pkg).confidence, Confidence::Fallback);
    }

    #[test]
    fn multi_screen_splash_packs_do_not_count() {
        let s = Scratch::new();
        // One file with the same logo for a small screen and a large one: no screen of its own.
        let mut pack = png_header(128, 114);
        pack.extend(png_header(384, 400));
        s.file("jogo/splash.bar", &pack);
        // The game's own art: full-width bars of a 240 screen.
        let mut own = png_header(240, 150);
        own.extend(png_header(240, 80));
        s.file("jogo/jogo.bar", &own);
        s.file("jogo/jogo.mod", b"");
        let found = resolution(&single(&s, "jogo"));
        assert_eq!(found.value, Resolution::new(240, 320));
        assert_eq!(found.confidence, Confidence::Weak);
    }

    #[test]
    fn falls_back_without_clues() {
        let s = Scratch::new();
        s.file("game/a.mod", b"");
        let pkg = single(&s, "game");
        assert_eq!(resolution(&pkg).confidence, Confidence::Fallback);
        assert_eq!(version(&pkg).value, BrewVersion::FALLBACK);
    }
}
