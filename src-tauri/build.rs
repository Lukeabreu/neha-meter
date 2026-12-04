use std::{path::Path, process::Command};

fn main() {
    println!("cargo:rustc-env=NEHA_BUILD_COMMIT={}", build_commit());
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    // A missing path would rerun this script on every build, which a worktree hits
    // because its `.git` is a file.
    let head_log = Path::new("../.git/logs/HEAD");
    if head_log.exists() {
        println!("cargo:rerun-if-changed={}", head_log.display());
    }

    // WinDivert only opens from an elevated process. Debug builds stay unelevated so
    // `tauri dev` and the test binaries run without a UAC prompt.
    let release = std::env::var("PROFILE").is_ok_and(|profile| profile == "release");
    let mut attributes = tauri_build::Attributes::new();
    if release {
        attributes = attributes.windows_attributes(
            tauri_build::WindowsAttributes::new().app_manifest(include_str!("app.manifest")),
        );
    }
    tauri_build::try_build(attributes).expect("failed to run the Tauri build script");
}

fn build_commit() -> String {
    let commit = std::env::var("GITHUB_SHA").ok().or_else(|| {
        let output = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .output()
            .ok()?;
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    });
    match commit.as_deref().map(str::trim) {
        Some(commit) if commit.len() >= 7 && commit.is_ascii() => commit[..7].to_owned(),
        _ => "unknown".to_owned(),
    }
}
