fn main() {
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
