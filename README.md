# Arusin Browser

Browser ringan bershell **Rust** (Tauri v2), dibuat buat Windows (`.exe`) dan Android (`.apk`).

## Jujur soal engine-nya

Arus **bukan fork Chromium penuh** — nge-fork dan nge-build Chromium dari nol itu proyek
sekelas Google, butuh puluhan GB source dan mesin build khusus. Yang dipakai Arus:

- **Windows:** WebView2, engine resmi Microsoft yang berbasis **Chromium** (sama kayak Edge).
- **Android:** Android System WebView, juga berbasis **Chromium** (sama kayak Chrome di HP).

Jadi halaman web dirender engine Chromium beneran, sedangkan jendela, tab, toolbar, dan
logika browser-nya ditulis pakai Rust. Hasilnya file kecil dan cepat, bukan ratusan MB.

## Ciri khas Arus

Arah UI-nya ngambil yang enak dari browser lain — daftar tab vertikal
ala sidebar Arc (di HP jadi drawer yang digeser masuk), halaman awal
ala Chrome, pengaturan berkategori ala Edge — tapi identitasnya punya
Arus sendiri, konsisten di Windows dan Android (Capacitor):

- **Logo teks `Arus.`** — titiknya selalu warna aksen.
- **Aksen bawaan teal sungai** — `#0e7c86` di tema terang, `#4cc3cf`
  di tema gelap. Ini default-nya kalau kamu belum custom; preset tema
  dan warna bebas tetap bisa dipakai kapan aja.
- **Garis aliran** — garis lengkung tipis flat warna aksen (tanpa
  gradasi) di header drawer tab, di bawah logo halaman awal, dan di
  header pengaturan.
- **Sapaan halaman awal** — ngikutin waktu, bahasa santai: "pagi, mau
  ke mana?", "malam, masih melek?", dan sejenisnya.
- **Indikator tab khas** — tab tidur ditandai ikon ombak kecil, tab
  privat/ember ditandai ikon api warna ember plus hitung mundur.
- **Bahasa UI Indonesia santai** — bukan terjemahan kaku menu browser
  lain.

## Fitur

- **Multi-tab** — tab bar di atas, tombol `+` / `Ctrl+T` buat tab baru, `×` buat nutup.
- **Toolbar** — back, forward, reload, home, dan address bar yang nerima URL
  (`wikipedia.org`) maupun kata kunci pencarian.
- **Tampilan ala Chrome** — tanpa title bar bawaan Windows: tab strip jadi
  bar paling atas, menyatu dengan tombol minimize/maximize/close di kanan.
  Area kosong tab strip bisa diseret buat pindah jendela, dobel-klik buat
  maximize/kembalikan. Tab membulat menyatu toolbar, omnibox pill dengan
  ikon gembok/pencarian, bookmark bar, halaman awal dengan kolom pencarian
  besar dan shortcut tiles. Flat dan netral, tanpa gradasi/emoji.
- **Setup pertama kali** — pas pertama dibuka, Arus menampilkan perkenalan
  singkat plus pilihan tema terang/gelap, warna aksen, latar halaman
  awal, dan (khusus Windows) pasang extension Chrome dari Chrome Web Store;
  bisa dilewati, dan bisa dijalankan lagi dari panel "sesuaikan arus"
  (tombol "jalankan setup lagi"). Penandanya `setup_done` di `settings.json`.
- **Tema dark/light** — tombol matahari/bulan di toolbar, pilihan tersimpan permanen.
- **Custom warna & latar** — tombol palet di toolbar (atau "sesuaikan arus"
  di pojok kanan bawah halaman awal) membuka panel kustomisasi: 12 preset
  tema (arus teal, tengah malam, hutan, senja, mawar, anggur, samudra,
  pasir, mint, bara, grafit, salju) yang mengatur tema + aksen + latar
  sekaligus, warna aksen dari swatch atau color picker bebas, latar
  halaman awal dari warna preset, warna bebas, atau gambar dari URL.
  Semua tersimpan di `settings.json`.
- **Bookmark** — klik ☆ buat simpan halaman, ★ lagi buat hapus; bookmark tampil di
  bookmark bar dan tersimpan di `bookmarks.json` di folder data aplikasi, jadi
  nggak hilang pas browser ditutup.
- **Tab sleeping hemat RAM** — tab yang tidak aktif selama 5 menit webview-nya
  di-unload total (RAM dibebaskan), tab-nya ditandai ikon bulan; klik tab-nya, halaman
  di-load ulang dari URL terakhir. Durasi bisa diubah lewat env `ARUS_SLEEP_SECS`.
- **WebView2 irit memori (Windows)** — Arus memasang argumen Chromium hemat lewat
  `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` sebelum jalan: background networking,
  sync, component update, dan fitur Translate/MediaRouter dimatikan,
  cache dibatasi, proses renderer dibatasi 4, heap JS dibatasi 512 MB.
  Kalau env itu sudah kamu set sendiri, Arus tidak menimpanya.
- **Extension Chrome (Windows)** — klik tombol puzzle, tempel link Chrome
  Web Store atau ID extension di panel, klik pasang: Arus mengunduh `.crx`
  resmi dari Google (`clients2.google.com`) dan memasangnya ke folder
  `extensions` di folder data aplikasi. Restart Arus, extension aktif di
  semua tab. Pasang ulang = update (folder lama diganti). Cara manual tetap
  bisa: taruh folder extension unpacked (`extensions/nama/manifest.json`)
  atau salin dari Chrome yang sudah terpasang
  (`%LOCALAPPDATA%\Google\Chrome\User Data\Default\Extensions\<id>\<versi>`),
  lalu restart. Hapus = hapus subfolder-nya lalu restart. Tidak ada update
  otomatis dan tidak semua extension jalan; yang butuh API khusus Chrome
  (sinkronisasi akun, tab group) bisa gagal, dan extension berbayar/
  terbatas wilayah/akun mungkin tidak bisa diunduh.
- **Tab privat/ember (Windows)** — tombol api di toolbar atau
  `Ctrl+Shift+N`, pilih umur 5/15/30/60 menit: tab incognito WebView2
  dengan hitung mundur `mm:ss` di tab strip yang menutup sendiri pas
  waktunya habis. Tidak masuk riwayat, session restore, atau bookmark
  (bintang nonaktif), tidak ditidurkan tab-sleeping, dan extension mati. Profilnya terpisah per tab (`private-profile-*` di folder data,
  dihapus saat tab ditutup) supaya tidak bentrok environment WebView2
  dengan tab biasa yang extension-nya aktif
  di dalamnya. Jujur: ini bukan anonim — situs tetap melihat IP kamu,
  jaringan/ISP tetap tahu domain yang dihubungi, dan file yang diunduh
  dari tab privat tetap tersimpan di folder Downloads.
- **Blokir iklan & tracker (Windows, bawaan aktif)** — daftar 79 domain
  iklan/tracker umum (doubleclick, googlesyndication, taboola, outbrain,
  criteo, pixel facebook, hotjar, mixpanel, dan kawan-kawan) ditolak di
  level halaman: fetch/XHR/beacon ke domain itu dijawab kosong, elemen
  iframe/img/script dari domain itu dibuang, wadah iklan umum
  disembunyikan. Toggle-nya di panel sesuaikan, berlaku buat tab baru.
  Jujur: ini bukan pemblokir jaringan penuh — iklan YouTube dan iklan
  yang disajikan dari domain situs itu sendiri tidak terblokir. Buat
  blokir yang lebih keras, pasang extension adblocker dari Chrome Web
  Store lewat tombol puzzle.
- **Riwayat (Windows)** — kunjungan tab biasa dicatat ke `history.json`
  (maksimal 1000, tab privat tidak pernah dicatat). Tombol riwayat di
  toolbar atau `Ctrl+H` membuka `arus://history`: cari, klik buat buka
  lagi, hapus semua, atau matikan pencatatannya. Toggle juga ada di
  panel sesuaikan.
- **Session restore (Windows, bawaan aktif)** — URL tab non-privat
  disimpan ke `session.json`; pas Arus dibuka lagi tab-tabnya pulih,
  cuma tab aktif yang dimuat dan sisanya tidur biar hemat RAM. Bisa
  dimatikan di panel sesuaikan.
- **Download manager (Windows)** — unduhan dari tab mana pun masuk
  folder Downloads Windows dengan nama unik kalau bentrok, dicatat ke
  `downloads.json` (jalan/selesai/gagal, maksimal 100), dan ada toast
  kecil di strip pas selesai/gagal. Tombol unduhan di toolbar membuka
  `arus://downloads` plus tombol buka folder unduhan.
- **DNS terenkripsi / DoH (Windows)** — di panel sesuaikan pilih
  Cloudflare, Google, Quad9, atau AdGuard; Arus menambahkan argumen
  `--dns-over-https-mode=secure` + template penyedianya ke WebView2.
  Berlaku setelah restart Arus. Kalau kamu sudah mengatur
  `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` sendiri, Arus tidak
  mengutak-atiknya sama sekali (termasuk DoH ini tidak dipasang).
- **Translate (Windows)** — tombol translate di toolbar menerjemahkan
  halaman aktif ke Bahasa Indonesia lewat Google Translate
  (`translate.google.com`), jadi URL halaman dikirim ke Google.
- **Impor bookmark Chrome (Windows)** — di panel sesuaikan, pilih file
  `.html` hasil *export bookmarks* Chrome; bookmark http/https yang
  belum ada masuk ke bookmark bar (dedupe), jumlah terimpor ditampilkan.
- **Sinkron bookmark** — tempel token sinkron yang sama di Arus PC,
  HP (Capacitor), dan ArusinOS (pengaturan → sinkron), bookmark
  nyambung lewat server Arus Sync (Cloudflare Workers + KV). Token
  cuma disimpan lokal per perangkat. Sesudah aktif, sinkron jalan
  otomatis tiap bookmark berubah dan tiap Arus dibuka; merge-nya
  gabungan dedupe per URL, tidak pernah menghapus bookmark lokal.
  Yang disinkron cuma bookmark, bukan riwayat/tab, dan penghapusan
  belum menyebar antar perangkat — batas jujurnya di
  [docs/SINKRON.md](docs/SINKRON.md).
- **Update tersedia di aplikasi** — Arus PC dan HP (Capacitor) mengecek
  rilis terbaru saat dibuka dan tiap 6 jam. Kalau ada build lebih baru,
  muncul tulisan "update tersedia" berisi versi, nomor build, dan
  ukuran unduhan. Klik tombolnya, installer (PC) atau apk (HP) diunduh
  langsung dari aplikasi dan dibuka, tidak usah ke GitHub. Tidak ada
  update diam-diam: unduhan hanya jalan sesudah diklik, dan gagal
  jaringan tidak menampilkan apa-apa. Catatan: versi pertama yang punya
  fitur ini tetap harus dipasang manual sekali.
- **Ekspor/impor bookmark Arus** — di panel sesuaikan, "ekspor
  bookmark" menulis `arus-bookmarks.json` (format `arus-bookmarks`
  versi 1) ke folder Downloads, "impor bookmark arus" membaca file
  itu di Arus lain lalu merge dedupe. Ini buat cadangan manual.
- **Buka URL dari luar (desktop)** — Arus menerima URL sebagai argumen
  proses, jadi aplikasi lain (misalnya KursorinAI) dan terminal bisa
  menyuruh Arus membuka halaman: `arus https://contoh.com` atau
  `arus --open https://contoh.com`. Cuma http/https yang dibuka,
  argumen lain diabaikan dengan aman; tab sesi sebelumnya tetap
  terpulihkan dan URL dari luar jadi tab aktif. Jujur: belum ada
  single-instance, jadi kalau Arus sudah jalan lalu dipanggil lagi,
  yang kebuka proses/jendela baru, bukan tab baru di jendela lama.
- Shortcut: `Ctrl+T` tab baru · `Ctrl+Shift+N` tab privat/ember ·
  `Ctrl+H` riwayat · `Ctrl+L` fokus address bar · `Ctrl+R` reload ·
  `Alt+←/→` back/forward.

Catatan Android: multi-webview belum didukung Tauri di mobile, jadi versi APK
satu webview tanpa multi-tab/bookmark/sleeping. Address bar tetap ada: bar
overlay ala Chrome (back, forward, reload, home, kolom alamat/pencarian)
disuntikkan ke setiap halaman, bisa disembunyikan lewat tombol chevron di
kanan bar dan dimunculkan lagi dari tombol kecil di pojok kanan atas. Tema,
warna aksen, dan latar halaman awal tetap bisa diganti dan tersimpan.
Keterbatasan overlay: di situs yang sangat agresif mengubah DOM, bar bisa
berkedip sesaat sebelum dipasang ulang; header fixed milik situs bisa
tertutup bar (sembunyikan bar kalau mengganggu).

## Buka URL dari luar

Arus bisa disuruh membuka halaman dari terminal atau aplikasi lain
lewat argumen proses (desktop saja; Android tidak pakai argumen).
Cuma URL `http://`/`https://` yang diterima, argumen lain diabaikan:

```bash
# Linux (binary hasil build / terpasang di PATH)
arus https://contoh.com
arus --open https://contoh.com
```

```bat
:: Windows, dari folder instalasi Arus (atau pakai path lengkap ke .exe-nya;
:: versi portable namanya Arus-Browser.exe)
Arus.exe https://contoh.com
Arus.exe --open https://contoh.com
```

Boleh lebih dari satu URL sekaligus, tiap URL jadi tab sendiri dan
yang terakhir yang aktif. Tab sesi sebelumnya tetap terpulihkan
seperti biasa. Catatan jujur: belum ada single-instance — kalau Arus
sudah jalan lalu perintah di atas dijalankan lagi, yang kebuka
proses/jendela baru, bukan tab baru di jendela yang lama.

## Ekosistem

Arus bagian dari ekosistem kecil buatan sendiri:

- **ArusinOS** — distro Linux turunan Ubuntu dengan Arusin Browser
  terpasang bawaan.
- **Arusin Browser** — browser ini; di ArusinOS dia browser bawaannya,
  di Windows/Android dia berdiri sendiri.
- **KursorinAI** — agen desktop yang bisa menyuruh Arus membuka URL
  lewat argumen proses di atas (`arus --open <url>`).

Situs ekosistemnya: <https://epep32.github.io/ArusinOS/>

Bookmark antar perangkat disinkronkan lewat server Arus Sync
(token yang sama di PC/HP/ArusinOS, pengaturan → sinkron), atau
manual lewat ekspor/impor `arus-bookmarks.json`. Cara kerja dan
batas jujurnya di [docs/SINKRON.md](docs/SINKRON.md).

## Download

Build dibuat otomatis oleh GitHub Actions setiap ada push ke `main`:

- Tab **Releases** — installer + `.exe` portable (Windows) dan `.apk`
  (Android) siap download.
- Tab **Actions** — artifact dari build terakhir, kalau release belum terbit.

### Windows: installer (disarankan)

Unduh **`Arus-Browser-Setup.exe`** dari Releases, jalankan, ikuti wizard-nya.
Installer NSIS ini memasang Arus untuk user kamu saja (tanpa hak admin),
membuat **shortcut di desktop** dan entri di **Start Menu**, dan mendaftarkan
uninstall di Settings. Kalau WebView2 Runtime belum ada, installer mengunduh
bootstrapper-nya otomatis.

**Pin ke taskbar:** Windows 10/11 tidak mengizinkan installer mem-pin aplikasi
ke taskbar — itu keputusan Microsoft, pin hanya boleh dilakukan user sendiri.
Caranya gampang: klik kanan shortcut Arus di desktop (atau ikonnya di Start
Menu / taskbar saat Arus jalan), pilih **"Pin to taskbar"**. Sekali pin,
nempel permanen.

Versi portable tetap ada: `Arus-Browser.exe` bisa langsung dijalankan tanpa
instal, tapi tidak membuat shortcut apa pun.

### Android versi Capacitor (baru, terpisah)

`Arus-Browser-Capacitor.apk` adalah versi HP berbasis **Capacitor** di folder
`capacitor/`, dirilis berdampingan dengan APK Tauri (id aplikasi beda, bisa
diinstal dua-duanya). Shell-nya (tab strip, toolbar, halaman awal) UI HTML
ala Chrome, sedangkan tiap tab adalah WebView Android asli dari plugin native
sendiri (`capacitor/native/ArusBrowserPlugin.java`) yang ditempel di bawah
toolbar. Jadi address bar-nya asli di shell, bukan overlay suntikan, dan
multi-tab-nya beneran: satu WebView per tab, tab nganggur 5 menit di-unload
(tab tidur), `window.open`/`target=_blank` membuka tab baru. Bookmark,
tema dark/light, warna aksen, latar halaman awal, dan setup pertama kali
sama kayak versi lain dan tersimpan di HP. Unduhan diteruskan ke aplikasi
luar Android; skema non-http (tel:, mailto:, intent:) juga dilempar keluar.
Proyek `android/` tidak di-commit: CI generate sendiri lewat
`cap add android` + `capacitor/scripts/prepare-android.mjs`.

Catatan APK: build release semua arsitektur yang ditandatangani kunci debug,
jadi bisa langsung diinstal (aktifkan "instal dari sumber tidak dikenal"),
tapi bukan build Play Store.

Di Windows, Arus butuh WebView2 Runtime — di Windows 10/11 modern biasanya
sudah terpasang bawaan. Kalau belum, installer yang mengurusnya, atau unduh
gratis dari Microsoft buat versi portable.

## Build sendiri

Butuh Rust, Node.js, dan (buat Android) Java 17 + Android SDK/NDK.

```bash
python scripts/make_icon.py  # bikin icons/icon.png + icon.ico
npm install
npm run tauri build          # Windows: .exe di src-tauri/target/release/
npm run tauri android init   # sekali saja
npm run tauri android build --debug --apk
```

## Struktur

- `src/index.html` — strip UI: tab bar, toolbar, bookmark bar, tema
- `src/start.html` — halaman awal tiap tab baru
- `src-tauri/src/lib.rs` — shell Rust: multi-tab webview, tab privat/ember,
  adblock level halaman, riwayat, session restore, download manager,
  bookmark JSON + impor Chrome + ekspor/impor format Arus, buka URL dari
  argumen CLI, tema, tab sleeping, argumen WebView2/DoH
- `docs/SINKRON.md` — cara kerja sinkron bookmark dan batas jujurnya
- `.github/workflows/build.yml` — CI yang nge-build `.exe` + `.apk` dan nerbitin release

## Inspirasi & kredit

Arus terinspirasi [Madify](https://github.com/madriztra/Madify) —
browser ringan Windows bershell Rust yang merender halaman pakai
WebView2. Dari Madify datang ide tab privat/ember yang menutup
sendiri, adblock bawaan, DNS terenkripsi, dan preset tema. Pola
UI-nya juga ngambil referensi dari browser lain: pengelolaan tab
sidebar ala **Arc**, halaman awal/shortcut dan extension ala
**Chrome**, serta toolbar dan pengaturan berkategori ala
**Microsoft Edge**.

Arus adalah proyek terpisah: bukan fork Madify (atau browser mana
pun), tidak berafiliasi dengan pembuatnya, dan seluruh kodenya
ditulis sendiri. Terima kasih buat inspirasinya.

## Lisensi

Arusin Browser adalah perangkat lunak open source berlisensi
[MIT](LICENSE) — bebas dipakai, diubah, dan disebar ulang, asal
pemberitahuan copyright dan lisensinya tetap disertakan.

Catatan: lisensi MIT itu berlaku buat kode Arus sendiri. Engine yang
dipakai buat merender halaman web bukan bagian dari Arus: WebView2
adalah milik Microsoft dan Android System WebView adalah milik Google,
masing-masing tunduk pada ketentuan lisensinya sendiri.
