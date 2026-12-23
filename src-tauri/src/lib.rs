use tauri::{WebviewUrl, WebviewWindowBuilder};

/// Toolbar melayang + shortcut keyboard, disuntikkan ke setiap halaman.
/// Di halaman awal lokal script ini diam saja (halaman awal punya UI sendiri),
/// di about:blank dia menggambar ulang halaman awal sederhana.
const TOOLBAR_JS: &str = include_str!("toolbar.js");

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Arus")
                .inner_size(1280.0, 800.0)
                .min_inner_size(420.0, 480.0)
                .initialization_script(TOOLBAR_JS)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("gagal menjalankan Arus Browser");
}
