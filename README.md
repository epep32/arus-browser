# Arus Browser

Browser ringan bershell **Rust** (Tauri v2), dibuat buat Windows (`.exe`) dan Android (`.apk`).

## Jujur soal engine-nya

Arus **bukan fork Chromium penuh** — nge-fork dan nge-build Chromium dari nol itu proyek
sekelas Google, butuh puluhan GB source dan mesin build khusus. Yang dipakai Arus:

- **Windows:** WebView2, engine resmi Microsoft yang berbasis **Chromium** (sama kayak Edge).
- **Android:** Android System WebView, juga berbasis **Chromium** (sama kayak Chrome di HP).

Jadi halaman web dirender engine Chromium beneran, sedangkan jendela, toolbar, dan
logika browser-nya ditulis pakai Rust. Hasilnya file kecil dan cepat, bukan ratusan MB.

## Fitur

- Halaman awal dengan kolom alamat/pencarian
- Toolbar melayang di setiap halaman: back, forward, reload, home, kolom alamat
- Ketik alamat (`wikipedia.org`) atau kata kunci pencarian, dua-duanya bisa
- Shortcut keyboard:
  - `Ctrl+L` / `Ctrl+K` — fokus ke kolom alamat
  - `Alt+←` / `Alt+→` — back / forward
  - `Ctrl+R` / `F5` — reload
  - `Ctrl+T` — kembali ke halaman awal

## Download

Build dibuat otomatis oleh GitHub Actions setiap ada push ke `main`:

- Tab **Releases** — file `.exe` (Windows) dan `.apk` (Android) siap download.
- Tab **Actions** — artifact dari build terakhir, kalau release belum terbit.

Catatan APK: ini build debug yang ditandatangani kunci debug, jadi bisa langsung
diinstal (aktifkan "instal dari sumber tidak dikenal"), tapi bukan build Play Store.

Di Windows, `.exe`-nya butuh WebView2 Runtime — di Windows 10/11 modern biasanya
sudah terpasang bawaan. Kalau belum, unduh gratis dari Microsoft.

## Build sendiri

Butuh Rust, Node.js, dan (buat Android) Java 17 + Android SDK/NDK.

```bash
npm install
npm run tauri build          # Windows: .exe di src-tauri/target/release/
npm run tauri android init   # sekali saja
npm run tauri android build --debug --apk
```

## Struktur

- `src/` — halaman awal (HTML/CSS/JS)
- `src-tauri/src/lib.rs` — shell Rust, bikin jendela dan nyuntik toolbar
- `src-tauri/src/toolbar.js` — toolbar melayang yang muncul di tiap halaman
- `.github/workflows/build.yml` — CI yang nge-build `.exe` + `.apk` dan nerbitin release
