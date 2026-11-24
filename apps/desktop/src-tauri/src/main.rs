// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // NVIDIA's driver on Wayland: with explicit sync, WebKitGTK's GPU renderer kills the
    // window at start ("Error 71 (Protocol error) dispatching to Wayland display"). Turning
    // the GPU renderer off instead (WEBKIT_DISABLE_DMABUF_RENDERER) leaves the transparent
    // windows blank but for what was last repainted. Only NVIDIA's driver reads this. Set
    // before any thread starts or the driver loads; a value the user set is kept.
    #[cfg(target_os = "linux")]
    if std::env::var_os("__NV_DISABLE_EXPLICIT_SYNC").is_none() {
        std::env::set_var("__NV_DISABLE_EXPLICIT_SYNC", "1");
    }
    hindsight_desktop_lib::run();
}
