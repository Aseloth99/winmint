// No console window in release builds (`--cli` joins the caller's console itself, see cli_io.rs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    app_kit::libraries::from_windows_only();
    // A development build never uses the real settings or the real "Açılışta Başlat" value (`WINMINT_HOME` can point
    // anywhere else).
    if cfg!(debug_assertions) && std::env::var_os("WINMINT_HOME").is_none() {
        let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_default();
        // SAFETY: no other thread exists yet.
        unsafe {
            std::env::set_var("WINMINT_HOME", base.join("WinMint-dev"));
            std::env::set_var("WINMINT_NO_REGISTRY", "1");
        }
    }
    winmint_lib::run()
}
