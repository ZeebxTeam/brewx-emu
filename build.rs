//! Stamps the build into every binary: the nightly pipeline sets `BREWX_BUILD`, and a build from
//! a working tree says so instead of pretending to be a nightly.

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=BREWX_BUILD");
    // The default below changes when HEAD does, but Cargo only reruns a build script for files
    // it is told about.
    println!("cargo:rerun-if-changed=.git/HEAD");

    let build = std::env::var("BREWX_BUILD")
        .ok()
        .map(|b| b.trim().to_owned())
        .filter(|b| !b.is_empty())
        .unwrap_or_else(|| {
            let sha = Command::new("git")
                .args(["rev-parse", "--short=7", "HEAD"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
                .unwrap_or_default();
            match sha.as_str() {
                "" => "dev".to_owned(),
                sha => format!("dev.{sha}"),
            }
        });
    println!("cargo:rustc-env=BREWX_BUILD={build}");
}
