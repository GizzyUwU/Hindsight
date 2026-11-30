//! On Windows, give the daemon the app's icon and a name, so Task Manager shows Byte and
//! "Hindsight background tracker" instead of a blank window and `hindsight-daemon.exe`.
//!
//! A release build also links the Visual C++ runtime in (`static_vcruntime`, as `tauri-build`
//! does for the app). Linked the default way, the daemon needs `VCRUNTIME140.dll` from the
//! Visual C++ Redistributable, which a clean Windows doesn't have: there it died the moment
//! it started, with no window to say so, and setup waited on "Starting the tracker..." forever.

const ICON: &str = "../../apps/desktop/src-tauri/icons/icon.ico";

fn main() {
    println!("cargo:rerun-if-changed={ICON}");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = tauri_winres::WindowsResource::new();
        res.set_icon(ICON)
            .set("FileDescription", "Hindsight background tracker")
            .set("ProductName", "Hindsight")
            // The same as `bundle.publisher` and `bundle.copyright` in tauri.conf.json, which
            // the app's exe and the installer get theirs from.
            .set("CompanyName", "mixid_mbb")
            .set("LegalCopyright", "© 2026 mixid_mbb");
        res.compile().expect("embedding the daemon's icon");
        if std::env::var("PROFILE").as_deref() == Ok("release") {
            static_vcruntime::metabuild();
        }
    }
}
