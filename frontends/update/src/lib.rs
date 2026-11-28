//! Nightly update check and in-place install, for the frontends only.
//!
//! This lives outside the `brewx` library on purpose: the library decodes games and knows nothing
//! about the network, and replacing the executable of the process that is running is a frontend
//! concern. What this crate needs from the library is a single constant, [`brewx::BUILD`].
//!
//! The nightly release carries a `nightly.json` manifest next to the assets:
//!
//! ```json
//! {
//!   "version": "0.1.0",
//!   "build": "2026-11-27.abc1234",
//!   "commit": "abc1234",
//!   "date": "2026-11-27T05:00:00Z",
//!   "assets": { "windows-x64": { "file": "brewx-nightly-windows-x64.zip", "sha256": "…" } }
//! }
//! ```
//!
//! Both platforms ship the whole install folder as a zip. Windows cannot replace DLLs that the
//! running process has loaded, so the swap is done by a small script that waits for this process
//! to exit, copies over the folder and starts the new binary.

use std::collections::BTreeMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const REPO: &str = "ZeebxTeam/brewx-emu";
const TAG: &str = "nightly";
const MANIFEST: &str = "nightly.json";
/// Larger than any nightly asset we ship and small enough to refuse a hostile response.
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;
const MAX_MANIFEST: u64 = 256 * 1024;

/// The build this binary was made from, as stamped by `brewx`'s build script.
pub const fn current_build() -> &'static str {
    brewx::BUILD
}

/// A nightly build is stamped with the UTC date it was made: `2026-11-27.abc1234`.
pub fn is_nightly(build: &str) -> bool {
    let bytes = build.as_bytes();
    bytes.len() > 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'.'
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[8..10].iter().all(u8::is_ascii_digit)
}

/// The key this platform has in the manifest, or `None` where no nightly is built.
pub fn platform() -> Option<&'static str> {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("windows-x64")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("linux-x64")
    } else {
        None
    }
}

/// Where the manifest is fetched from. `BREWX_UPDATE_URL` points the updater somewhere else, which
/// is also how the installer is exercised without publishing a release.
pub fn manifest_url() -> String {
    std::env::var("BREWX_UPDATE_URL")
        .ok()
        .filter(|u| !u.trim().is_empty())
        .unwrap_or_else(|| {
            format!("https://github.com/{REPO}/releases/download/{TAG}/{MANIFEST}")
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub file: String,
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub build: String,
    pub commit: String,
    pub date: String,
    pub assets: BTreeMap<String, Asset>,
}

impl Release {
    pub fn asset_for_this_platform(&self) -> Option<&Asset> {
        self.assets.get(platform()?)
    }

    /// The date the build was made, if it is a nightly build.
    pub fn day(&self) -> &str {
        self.build.get(..10).unwrap_or(&self.build)
    }
}

/// What checking found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Check {
    /// A binary from a working tree: nothing may overwrite it. The remote build is still
    /// reported, for `--check`.
    NotNightly { remote: String },
    UpToDate { build: String },
    Available(Release),
}

/// Fetches the manifest and compares it with the running build. A build from a working tree is
/// never "available": the updater must not replace what the developer just compiled.
pub fn check() -> Result<Check, String> {
    let remote = fetch()?;
    if !is_nightly(current_build()) {
        return Ok(Check::NotNightly {
            remote: remote.build,
        });
    }
    if remote.build.as_str() > current_build() {
        Ok(Check::Available(remote))
    } else {
        Ok(Check::UpToDate {
            build: remote.build,
        })
    }
}

/// The manifest, whatever this binary is: `--check` on a development build still wants to show
/// what the latest nightly is.
pub fn fetch() -> Result<Release, String> {
    let url = manifest_url();
    let text = http_text(&url, MAX_MANIFEST)?;
    parse_manifest(&text).map_err(|e| format!("{url}: {e}"))
}

pub fn parse_manifest(text: &str) -> Result<Release, String> {
    let value: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("manifesto inválido: {e}"))?;
    let field = |name: &str| {
        value
            .get(name)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| format!("manifesto sem {name}"))
    };
    let mut assets = BTreeMap::new();
    let map = value
        .get("assets")
        .and_then(serde_json::Value::as_object)
        .ok_or("manifesto sem assets")?;
    for (key, asset) in map {
        let file = asset
            .get("file")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("asset {key} sem file"))?;
        let sha256 = asset
            .get("sha256")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| format!("asset {key} sem sha256"))?;
        assets.insert(
            key.clone(),
            Asset {
                file: file.to_owned(),
                sha256: sha256.to_owned(),
            },
        );
    }
    Ok(Release {
        build: field("build")?,
        commit: field("commit")?,
        date: field("date")?,
        assets,
    })
}

/// Downloads the asset, checks it against the manifest and stages it next to the install folder;
/// the last step is done by a helper that runs after this process exits.
///
/// `relaunch` starts the new build again with the same arguments — what the Qt frontend wants.
/// The headless frontend passes `false`: it was told to update, not to run a game.
///
/// `report` receives short, user-facing progress lines.
pub fn install(
    release: &Release,
    relaunch: bool,
    report: &mut dyn FnMut(&str),
) -> Result<(), String> {
    if !is_nightly(current_build()) && std::env::var("BREWX_UPDATE_URL").is_err() {
        return Err("este binário não veio de uma nightly; a atualização está desativada".into());
    }
    let asset = release
        .asset_for_this_platform()
        .ok_or_else(|| format!("a nightly não publica build para {:?}", platform()))?;
    let url = asset_url(&asset.file);
    report(&format!("baixando {}…", asset.file));
    let bytes = http_bytes(&url, MAX_DOWNLOAD)?;
    report(&format!(
        "conferindo o sha256 ({} MB)…",
        bytes.len() / (1024 * 1024)
    ));
    let digest = sha256_hex(&bytes);
    if !digest.eq_ignore_ascii_case(asset.sha256.trim()) {
        return Err(format!(
            "o download não confere com o manifesto (sha256 {digest}, esperado {})",
            asset.sha256
        ));
    }

    let exe = std::env::current_exe().map_err(|e| format!("não sei onde estou: {e}"))?;
    let install_dir = exe
        .parent()
        .ok_or("não sei onde estou")?
        .to_path_buf();
    let updates = install_dir.join(".update");
    let staging = updates.join(&release.build);
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)
        .map_err(|e| format!("{}: {e}", staging.display()))?;
    report("extraindo…");
    extract(&bytes, &staging)?;

    report("aplicando; o brewx vai reiniciar…");
    spawn_helper(&install_dir, &staging, &exe, relaunch)?;
    Ok(())
}

fn asset_url(file: &str) -> String {
    let manifest = manifest_url();
    match manifest.rsplit_once('/') {
        Some((base, _)) => format!("{base}/{file}"),
        None => file.to_owned(),
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    use std::fmt::Write as _;
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn http_bytes(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let mut response = agent()
        .get(url)
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| format!("{url}: {e}"))
}

/// One agent for the process: the nightly assets are large, so a slow link must not trip the
/// default timeouts, but an unreachable host must not hang the updater either.
fn agent() -> ureq::Agent {
    static AGENT: std::sync::OnceLock<ureq::Agent> = std::sync::OnceLock::new();
    AGENT
        .get_or_init(|| {
            let config = ureq::Agent::config_builder()
                .timeout_connect(Some(std::time::Duration::from_secs(15)))
                .timeout_global(Some(std::time::Duration::from_secs(600)))
                .build();
            ureq::Agent::new_with_config(config)
        })
        .clone()
}

fn http_text(url: &str, limit: u64) -> Result<String, String> {
    let bytes = http_bytes(url, limit)?;
    String::from_utf8(bytes).map_err(|e| format!("{url}: resposta não é UTF-8: {e}"))
}

/// Unpacks the asset into `dest`, refusing entries that would escape it.
fn extract(bytes: &[u8], dest: &Path) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| format!("zip inválido: {e}"))?;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("zip inválido: {e}"))?;
        let Some(relative) = entry.enclosed_name() else {
            return Err(format!(
                "o zip traz um caminho que sai da pasta: {}",
                entry.name()
            ));
        };
        let path = dest.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            continue;
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        let mut file = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        std::io::copy(&mut entry, &mut file).map_err(|e| format!("{}: {e}", path.display()))?;
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode));
        }
    }
    Ok(())
}

/// Writes and starts the script that swaps the folder after this process exits.
fn spawn_helper(
    install_dir: &Path,
    staging: &Path,
    exe: &Path,
    relaunch: bool,
) -> Result<(), String> {
    let updates = install_dir.join(".update");
    std::fs::create_dir_all(&updates).map_err(|e| format!("{}: {e}", updates.display()))?;
    let args: Vec<String> = if relaunch {
        std::env::args().skip(1).collect()
    } else {
        Vec::new()
    };

    #[cfg(windows)]
    {
        let script = updates.join("apply.ps1");
        let text = windows_helper(install_dir, staging, exe, &args, relaunch);
        // Windows PowerShell reads a BOM-less .ps1 as ANSI, which mangles non-ASCII install
        // paths; the BOM makes it UTF-8.
        let mut bytes = vec![0xef, 0xbb, 0xbf];
        bytes.extend_from_slice(text.as_bytes());
        std::fs::write(&script, bytes).map_err(|e| format!("{}: {e}", script.display()))?;
        // Not waited on: the script waits for this process, so waiting here would deadlock. A
        // dropped `Child` leaves the process running on its own.
        let _child = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
            ])
            .arg(&script)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("não consegui iniciar o atualizador: {e}"))?;
        Ok(())
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let script = updates.join("apply.sh");
        let text = unix_helper(install_dir, staging, exe, &args, relaunch);
        std::fs::write(&script, text).map_err(|e| format!("{}: {e}", script.display()))?;
        let _ = std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755));
        Command::new("sh")
            .arg(&script)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("não consegui iniciar o atualizador: {e}"))?;
        Ok(())
    }

    #[cfg(not(any(windows, unix)))]
    {
        let _ = (install_dir, staging, exe, args);
        Err("atualização automática não existe nesta plataforma".into())
    }
}

#[cfg(windows)]
fn windows_helper(
    install: &Path,
    staging: &Path,
    exe: &Path,
    args: &[String],
    relaunch: bool,
) -> String {
    let ps = |s: &str| format!("'{}'", s.replace('\'', "''"));
    let quoted: Vec<String> = args.iter().map(|a| ps(a)).collect();
    let arguments = if quoted.is_empty() {
        "@()".to_owned()
    } else {
        format!("@({})", quoted.join(", "))
    };
    let start = if relaunch {
        format!(
            "    Start-Process -FilePath {exe} -ArgumentList {arguments} -WorkingDirectory $install\n",
            exe = ps(&exe.display().to_string()),
        )
    } else {
        String::new()
    };
    format!(
        "\
# Generated by brewx: waits for the emulator to close, swaps the install folder, starts it again.
$ErrorActionPreference = 'Stop'
$install = {install}
$staging = {staging}
$log = Join-Path $install '.update.log'
try {{
    $waitPid = {pid}
    while (Get-Process -Id $waitPid -ErrorAction SilentlyContinue) {{ Start-Sleep -Milliseconds 250 }}
    Start-Sleep -Milliseconds 400
    Copy-Item -Path (Join-Path $staging '*') -Destination $install -Recurse -Force
    Remove-Item -LiteralPath $staging -Recurse -Force -ErrorAction SilentlyContinue
{start}    Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath (Split-Path $PSCommandPath) -Force -ErrorAction SilentlyContinue
}} catch {{
    ('erro ao atualizar: ' + $_) | Add-Content -LiteralPath $log
}}
",
        install = ps(&install.display().to_string()),
        staging = ps(&staging.display().to_string()),
        pid = std::process::id(),
        start = start,
    )
}

#[cfg(unix)]
fn unix_helper(
    install: &Path,
    staging: &Path,
    exe: &Path,
    args: &[String],
    relaunch: bool,
) -> String {
    let sh = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let quoted: Vec<String> = args.iter().map(|a| sh(a)).collect();
    let start = if relaunch {
        format!(
            "cd \"$install\" || exit 1\nexec {} {}\n",
            sh(&exe.display().to_string()),
            quoted.join(" ")
        )
    } else {
        String::new()
    };
    format!(
        "\
#!/bin/sh
# Generated by brewx: waits for the emulator to close, swaps the install folder, starts it again.
install={install}
staging={staging}
log=\"$install/.update.log\"
exec >>\"$log\" 2>&1
wait_pid={pid}
while kill -0 \"$wait_pid\" 2>/dev/null; do sleep 0.2; done
sleep 0.3
cp -a \"$staging/.\" \"$install/\" || {{ echo \"falha ao copiar $staging\"; exit 1; }}
rm -rf \"$staging\"
rm -f \"$0\"
rmdir \"$(dirname \"$0\")\" 2>/dev/null
{start}",
        install = sh(&install.display().to_string()),
        staging = sh(&staging.display().to_string()),
        pid = std::process::id(),
        start = start,
    )
}

/// The install folder of the running binary, which is what a frontend may show or clean.
pub fn install_dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const MANIFEST: &str = r#"{
        "version": "0.1.0",
        "build": "2026-11-27.abc1234",
        "commit": "abc1234",
        "date": "2026-11-27T05:00:00Z",
        "assets": {
            "windows-x64": { "file": "brewx-nightly-windows-x64.zip", "sha256": "aa" },
            "linux-x64": { "file": "brewx-nightly-linux-x64.zip", "sha256": "bb" }
        }
    }"#;

    #[test]
    fn manifest_round_trips() {
        let release = parse_manifest(MANIFEST).unwrap();
        assert_eq!(release.build, "2026-11-27.abc1234");
        assert_eq!(release.day(), "2026-11-27");
        assert_eq!(release.assets.len(), 2);
        assert_eq!(release.assets["linux-x64"].sha256, "bb");
    }

    #[test]
    fn a_manifest_without_assets_is_refused() {
        assert!(parse_manifest(r#"{"build":"x","commit":"y","date":"z"}"#).is_err());
    }

    #[test]
    fn only_dated_builds_are_nightlies() {
        assert!(is_nightly("2026-11-27.abc1234"));
        assert!(!is_nightly("dev.abc1234"));
        assert!(!is_nightly("2026-11-2.abc1234"));
        assert!(!is_nightly("2026-11-27"));
    }

    #[test]
    fn sha256_matches_the_known_vector() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn a_zip_that_escapes_the_folder_is_refused() {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("../escape.txt", options).unwrap();
        zip.write_all(b"x").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let dir = std::env::temp_dir().join(format!("brewx-update-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(extract(&bytes, &dir).is_err());
        assert!(!dir.join("escape.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
