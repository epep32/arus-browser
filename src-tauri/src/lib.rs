use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// Tinggi strip UI (tab + toolbar + bookmark bar) dalam piksel logis.
#[cfg(desktop)]
const UI_HEIGHT: f64 = 118.0;

/// Tab tidak aktif selama ini (detik) akan ditidurkan. Bisa diubah lewat
/// env ARUS_SLEEP_SECS, misal buat ngetes pakai 30.
#[cfg(desktop)]
fn sleep_after_secs() -> u64 {
    std::env::var("ARUS_SLEEP_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(300)
}

// ---------- bookmark & pengaturan: persisten ke JSON di app data dir ----------

#[derive(Clone, Serialize, Deserialize)]
struct Bookmark {
    title: String,
    url: String,
}

#[derive(Clone, Serialize, Deserialize)]
struct Settings {
    theme: String, // "dark" | "light"
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: "dark".into() }
    }
}

fn data_file(app: &AppHandle, name: &str) -> Option<std::path::PathBuf> {
    let dir = app.path().app_data_dir().ok()?;
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join(name))
}

fn load_bookmarks(app: &AppHandle) -> Vec<Bookmark> {
    data_file(app, "bookmarks.json")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_bookmarks(app: &AppHandle, list: &[Bookmark]) {
    if let Some(p) = data_file(app, "bookmarks.json") {
        if let Ok(s) = serde_json::to_string_pretty(list) {
            let _ = std::fs::write(p, s);
        }
    }
}

fn load_settings(app: &AppHandle) -> Settings {
    data_file(app, "settings.json")
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

#[tauri::command]
fn bookmark_list(app: AppHandle) -> Vec<Bookmark> {
    load_bookmarks(&app)
}

#[tauri::command]
fn bookmark_add(app: AppHandle, title: String, url: String) -> Vec<Bookmark> {
    let mut list = load_bookmarks(&app);
    if !list.iter().any(|b| b.url == url) {
        list.push(Bookmark { title, url });
        save_bookmarks(&app, &list);
    }
    list
}

#[tauri::command]
fn bookmark_remove(app: AppHandle, url: String) -> Vec<Bookmark> {
    let mut list = load_bookmarks(&app);
    list.retain(|b| b.url != url);
    save_bookmarks(&app, &list);
    list
}

#[tauri::command]
fn theme_get(app: AppHandle) -> String {
    load_settings(&app).theme
}

#[tauri::command]
fn theme_set(app: AppHandle, theme: String) -> String {
    let theme = if theme == "light" { "light" } else { "dark" }.to_string();
    if let Some(p) = data_file(&app, "settings.json") {
        let s = Settings { theme: theme.clone() };
        if let Ok(text) = serde_json::to_string_pretty(&s) {
            let _ = std::fs::write(p, text);
        }
    }
    theme
}

// ---------- normalisasi alamat: URL atau kata kunci pencarian ----------

fn normalize_input(input: &str) -> String {
    let teks = input.trim();
    if teks.is_empty() || teks == "arus://home" {
        return "arus://home".into();
    }
    if teks.starts_with("http://") || teks.starts_with("https://") {
        return teks.into();
    }
    if !teks.contains(char::is_whitespace) && teks.contains('.') {
        return format!("https://{teks}");
    }
    format!("https://www.google.com/search?q={}", urlencoding(teks))
}

fn urlencoding(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

// ---------- state tab (desktop: multi-webview) ----------

#[derive(Clone, Serialize)]
struct TabInfo {
    id: u64,
    title: String,
    url: String,
    active: bool,
    sleeping: bool,
}

#[cfg(desktop)]
struct Tab {
    id: u64,
    url: String,
    title: String,
    sleeping: bool,
    last_active: std::time::Instant,
}

#[cfg(desktop)]
#[derive(Default)]
struct Tabs {
    list: Vec<Tab>,
    active: u64,
    next_id: u64,
}

#[cfg(desktop)]
struct AppState {
    tabs: Mutex<Tabs>,
}

#[cfg(desktop)]
fn snapshot(tabs: &Tabs) -> Vec<TabInfo> {
    tabs.list
        .iter()
        .map(|t| TabInfo {
            id: t.id,
            title: t.title.clone(),
            url: t.url.clone(),
            active: t.id == tabs.active,
            sleeping: t.sleeping,
        })
        .collect()
}

#[cfg(desktop)]
fn emit_state(app: &AppHandle) {
    use tauri::Emitter;
    if let Some(state) = app.try_state::<AppState>() {
        let tabs = state.tabs.lock().unwrap();
        let _ = app.emit("arus-state", snapshot(&tabs));
    }
}

#[cfg(desktop)]
fn tab_label(id: u64) -> String {
    format!("tab-{id}")
}

#[cfg(desktop)]
fn title_from_url(url: &str) -> String {
    if url == "arus://home" {
        return "tab baru".into();
    }
    let host = url
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or(url)
        .trim_start_matches("www.");
    if host.is_empty() {
        "tab".into()
    } else {
        host.to_string()
    }
}

/// Bikin child webview buat satu tab di bawah strip UI.
#[cfg(desktop)]
fn spawn_tab_webview(app: &AppHandle, id: u64, url: &str) -> Result<(), String> {
    use tauri::{LogicalPosition, LogicalSize, WebviewBuilder, WebviewUrl};
    let window = app.get_window("main").ok_or("jendela utama tidak ada")?;
    let size = window.inner_size().map_err(|e| e.to_string())?;
    let scale = window.scale_factor().unwrap_or(1.0);
    let w = size.width as f64 / scale;
    let h = (size.height as f64 / scale - UI_HEIGHT).max(50.0);
    let target = if url == "arus://home" {
        WebviewUrl::App("start.html".into())
    } else {
        WebviewUrl::External(url.parse().map_err(|_| "url tidak valid".to_string())?)
    };
    window
        .add_child(
            WebviewBuilder::new(tab_label(id), target),
            LogicalPosition::new(0.0, UI_HEIGHT),
            LogicalSize::new(w, h),
        )
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Tampilkan tab aktif saja, sembunyikan sisanya, sesuaikan ukuran.
#[cfg(desktop)]
fn layout_tabs(app: &AppHandle) {
    use tauri::{LogicalPosition, LogicalSize};
    let Some(window) = app.get_window("main") else { return };
    let Ok(size) = window.inner_size() else { return };
    let scale = window.scale_factor().unwrap_or(1.0);
    let w = size.width as f64 / scale;
    let h = (size.height as f64 / scale - UI_HEIGHT).max(50.0);
    let Some(state) = app.try_state::<AppState>() else { return };
    let tabs = state.tabs.lock().unwrap();
    for t in &tabs.list {
        if let Some(wv) = app.get_webview(&tab_label(t.id)) {
            let _ = wv.set_position(LogicalPosition::new(0.0, UI_HEIGHT));
            let _ = wv.set_size(LogicalSize::new(w, h));
            if t.id == tabs.active {
                let _ = wv.show();
            } else {
                let _ = wv.hide();
            }
        }
    }
    if let Some(ui) = app.get_webview("ui") {
        let _ = ui.set_position(LogicalPosition::new(0.0, 0.0));
        let _ = ui.set_size(LogicalSize::new(w, UI_HEIGHT));
    }
}

#[cfg(desktop)]
fn current_snapshot(app: &AppHandle) -> Vec<TabInfo> {
    let state = app.state::<AppState>();
    let tabs = state.tabs.lock().unwrap();
    snapshot(&tabs)
}

#[cfg(desktop)]
#[tauri::command]
async fn tab_new(app: AppHandle, input: Option<String>) -> Result<Vec<TabInfo>, String> {
    let url = normalize_input(input.as_deref().unwrap_or(""));
    let id = {
        let state = app.state::<AppState>();
        let mut tabs = state.tabs.lock().unwrap();
        tabs.next_id += 1;
        let id = tabs.next_id;
        tabs.list.push(Tab {
            id,
            title: title_from_url(&url),
            url: url.clone(),
            sleeping: false,
            last_active: std::time::Instant::now(),
        });
        tabs.active = id;
        id
    };
    spawn_tab_webview(&app, id, &url)?;
    layout_tabs(&app);
    emit_state(&app);
    Ok(current_snapshot(&app))
}

#[cfg(desktop)]
#[tauri::command]
async fn tab_activate(app: AppHandle, id: u64) -> Result<Vec<TabInfo>, String> {
    let wake_url = {
        let state = app.state::<AppState>();
        let mut tabs = state.tabs.lock().unwrap();
        let mut wake = None;
        for t in tabs.list.iter_mut() {
            if t.id == id {
                t.last_active = std::time::Instant::now();
                if t.sleeping {
                    t.sleeping = false;
                    wake = Some(t.url.clone());
                }
            }
        }
        tabs.active = id;
        wake
    };
    if let Some(url) = wake_url {
        // Tab tidur dibangunkan: webview dibuat ulang dari URL tersimpan.
        spawn_tab_webview(&app, id, &url)?;
    }
    layout_tabs(&app);
    emit_state(&app);
    Ok(current_snapshot(&app))
}

#[cfg(desktop)]
#[tauri::command]
async fn tab_close(app: AppHandle, id: u64) -> Result<Vec<TabInfo>, String> {
    if let Some(wv) = app.get_webview(&tab_label(id)) {
        let _ = wv.close();
    }
    let empty = {
        let state = app.state::<AppState>();
        let mut tabs = state.tabs.lock().unwrap();
        tabs.list.retain(|t| t.id != id);
        if tabs.active == id {
            tabs.active = tabs.list.last().map(|t| t.id).unwrap_or(0);
        }
        tabs.list.is_empty()
    };
    if empty {
        return tab_new(app, None).await;
    }
    layout_tabs(&app);
    emit_state(&app);
    Ok(current_snapshot(&app))
}

#[cfg(desktop)]
#[tauri::command]
async fn tab_navigate(app: AppHandle, input: String) -> Result<Vec<TabInfo>, String> {
    let url = normalize_input(&input);
    let id = {
        let state = app.state::<AppState>();
        let mut tabs = state.tabs.lock().unwrap();
        let active = tabs.active;
        for t in tabs.list.iter_mut() {
            if t.id == active {
                t.url = url.clone();
                t.title = title_from_url(&url);
                t.sleeping = false;
                t.last_active = std::time::Instant::now();
            }
        }
        active
    };
    if url == "arus://home" {
        if let Some(wv) = app.get_webview(&tab_label(id)) {
            let _ = wv.close();
        }
        spawn_tab_webview(&app, id, &url)?;
    } else if let Some(wv) = app.get_webview(&tab_label(id)) {
        let parsed: tauri::Url = url.parse().map_err(|_| "url tidak valid".to_string())?;
        wv.navigate(parsed).map_err(|e| e.to_string())?;
    } else {
        spawn_tab_webview(&app, id, &url)?;
    }
    layout_tabs(&app);
    emit_state(&app);
    Ok(current_snapshot(&app))
}

#[cfg(desktop)]
fn eval_active(app: &AppHandle, script: &str) {
    let state = app.state::<AppState>();
    let active = state.tabs.lock().unwrap().active;
    if let Some(wv) = app.get_webview(&tab_label(active)) {
        let _ = wv.eval(script);
    }
}

#[cfg(desktop)]
#[tauri::command]
fn tab_back(app: AppHandle) {
    eval_active(&app, "history.back()");
}

#[cfg(desktop)]
#[tauri::command]
fn tab_forward(app: AppHandle) {
    eval_active(&app, "history.forward()");
}

#[cfg(desktop)]
#[tauri::command]
fn tab_reload(app: AppHandle) {
    eval_active(&app, "location.reload()");
}

#[cfg(desktop)]
#[tauri::command]
fn tab_list(app: AppHandle) -> Vec<TabInfo> {
    current_snapshot(&app)
}

/// Thread latar: sinkronkan URL tab dari webview-nya, dan tidurkan tab
/// tidak aktif yang sudah lama diam (webview ditutup, URL tetap disimpan).
#[cfg(desktop)]
fn start_watchdog(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(700));
        let mut changed = false;
        let mut to_sleep: Vec<u64> = Vec::new();
        {
            let Some(state) = app.try_state::<AppState>() else { continue };
            let mut tabs = state.tabs.lock().unwrap();
            let active = tabs.active;
            for t in tabs.list.iter_mut() {
                if t.sleeping {
                    continue;
                }
                if let Some(wv) = app.get_webview(&tab_label(t.id)) {
                    if let Ok(current) = wv.url() {
                        let s = current.to_string();
                        // Halaman awal lokal dilaporkan sebagai arus://home.
                        let shown = if s.contains("start.html") {
                            "arus://home".to_string()
                        } else {
                            s
                        };
                        if shown != t.url {
                            t.url = shown;
                            t.title = title_from_url(&t.url);
                            changed = true;
                        }
                    }
                }
                if t.id != active && t.last_active.elapsed().as_secs() >= sleep_after_secs() {
                    t.sleeping = true;
                    to_sleep.push(t.id);
                    changed = true;
                }
            }
        }
        for id in to_sleep {
            if let Some(wv) = app.get_webview(&tab_label(id)) {
                let _ = wv.close(); // unload: RAM webview dibebaskan
            }
        }
        if changed {
            emit_state(&app);
        }
    });
}

// ---------- versi mobile: satu webview (multi-webview belum didukung) ----------

#[cfg(mobile)]
#[tauri::command]
async fn tab_new(_app: AppHandle, _input: Option<String>) -> Result<Vec<TabInfo>, String> {
    Ok(vec![])
}
#[cfg(mobile)]
#[tauri::command]
async fn tab_activate(_app: AppHandle, _id: u64) -> Result<Vec<TabInfo>, String> {
    Ok(vec![])
}
#[cfg(mobile)]
#[tauri::command]
async fn tab_close(_app: AppHandle, _id: u64) -> Result<Vec<TabInfo>, String> {
    Ok(vec![])
}
#[cfg(mobile)]
#[tauri::command]
async fn tab_navigate(_app: AppHandle, _input: String) -> Result<Vec<TabInfo>, String> {
    Ok(vec![])
}
#[cfg(mobile)]
#[tauri::command]
fn tab_back(_app: AppHandle) {}
#[cfg(mobile)]
#[tauri::command]
fn tab_forward(_app: AppHandle) {}
#[cfg(mobile)]
#[tauri::command]
fn tab_reload(_app: AppHandle) {}
#[cfg(mobile)]
#[tauri::command]
fn tab_list(_app: AppHandle) -> Vec<TabInfo> {
    vec![]
}

// ---------- argumen WebView2 hemat memori (Windows) ----------

#[cfg(target_os = "windows")]
fn apply_webview2_args() {
    // Hanya set kalau user belum mengatur sendiri lewat env.
    if std::env::var_os("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS").is_none() {
        std::env::set_var(
            "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
            concat!(
                "--disable-background-networking ",
                "--disable-sync ",
                "--disable-extensions ",
                "--disable-component-update ",
                "--disable-domain-reliability ",
                "--disable-features=Translate,MediaRouter,OptimizationHints,",
                "AutofillServerCommunication,CertificateTransparencyComponentUpdater ",
                "--no-first-run ",
                "--disk-cache-size=67108864 ",
                "--media-cache-size=33554432 ",
                "--renderer-process-limit=4 ",
                "--js-flags=--max-old-space-size=512"
            ),
        );
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "windows")]
    apply_webview2_args();

    let builder = tauri::Builder::default().invoke_handler(tauri::generate_handler![
        tab_new,
        tab_activate,
        tab_close,
        tab_navigate,
        tab_back,
        tab_forward,
        tab_reload,
        tab_list,
        bookmark_list,
        bookmark_add,
        bookmark_remove,
        theme_get,
        theme_set
    ]);

    #[cfg(desktop)]
    let builder = builder
        .manage(AppState {
            tabs: Mutex::new(Tabs::default()),
        })
        .setup(|app| {
            use tauri::{LogicalPosition, LogicalSize, WebviewBuilder, WebviewUrl, WindowBuilder};
            let window = WindowBuilder::new(app, "main")
                .title("Arus")
                .inner_size(1280.0, 820.0)
                .min_inner_size(480.0, 520.0)
                .build()?;
            // Strip UI di atas: tab, toolbar, bookmark bar.
            window.add_child(
                WebviewBuilder::new("ui", WebviewUrl::App("index.html".into())),
                LogicalPosition::new(0.0, 0.0),
                LogicalSize::new(1280.0, UI_HEIGHT),
            )?;
            let handle = app.handle().clone();
            // Tab pertama.
            {
                let state = handle.state::<AppState>();
                let mut tabs = state.tabs.lock().unwrap();
                tabs.next_id = 1;
                tabs.active = 1;
                tabs.list.push(Tab {
                    id: 1,
                    url: "arus://home".into(),
                    title: "tab baru".into(),
                    sleeping: false,
                    last_active: std::time::Instant::now(),
                });
            }
            spawn_tab_webview(&handle, 1, "arus://home")
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            layout_tabs(&handle);
            // Resize jendela -> semua child webview ikut menyesuaikan.
            let handle2 = handle.clone();
            window.on_window_event(move |event| {
                if let tauri::WindowEvent::Resized(_) = event {
                    layout_tabs(&handle2);
                }
            });
            start_watchdog(handle);
            Ok(())
        });

    #[cfg(mobile)]
    let builder = builder.setup(|app| {
        use tauri::{WebviewUrl, WebviewWindowBuilder};
        WebviewWindowBuilder::new(app, "main", WebviewUrl::App("start.html".into())).build()?;
        Ok(())
    });

    builder
        .run(tauri::generate_context!())
        .expect("gagal menjalankan Arus Browser");
}
