# Sinkron Arus — cara kerja & batas jujur

## Status sekarang: sinkron bookmark jalan

Sinkron bookmark Arus **sudah jalan** lewat server Arus Sync
(Cloudflare Workers + KV, tier gratis):
`https://arus-sync.alvinor803.workers.dev/bookmarks`.

Dua cara masuk, dua-duanya jalan:

1. **Masuk dengan Google** (pengaturan → sinkron → tombolnya):
   browser sistem kebuka, pilih akun Google, selesai. Identitas
   akun Google jadi kunci data bookmark, jadi akun yang sama di
   PC/HP/ArusinOS = bookmark yang sama, tanpa tempel token.
   Di belakang layar: OAuth authorization code + PKCE, worker
   Arus Sync jadi perantara callback, Arus menerima token sesi
   sinkron (umur 90 hari, sesudah itu login lagi sekali).
   Syaratnya secret Google OAuth sudah diisi di worker; kalau
   belum, tombolnya menjawab jelas "belum diaktifkan".
   Selama aplikasi Google-nya mode Testing, cuma email yang
   didaftarkan sebagai test user yang bisa login; publik buat
   semua orang butuh verifikasi Google.
2. **Token manual**: tempel **token sinkron yang sama** di tiap perangkat
(Arus PC, Arus HP Capacitor, Arus di ArusinOS) lewat
pengaturan → sinkron, lalu "simpan token & sinkron". Token itu kunci
akunnya — token lain, data lain. Token cuma disimpan lokal per
perangkat (desktop: `sync.json` di folder data Arus; HP: localStorage
aplikasi), tidak pernah ikut ekspor, log, atau repo. Jangan bagikan
token ke siapa pun; hilang token = data sinkron tidak bisa diambil
lagi (bookmark lokal tetap aman).

Sesudah token tersimpan:

- **Sinkron sekarang** manual dari pengaturan, status terakhir
  (jumlah bookmark + waktu sinkron terakhir) kelihatan di sana.
- **Auto-sinkron** tiap bookmark berubah (tambah/hapus/impor) dan
  tiap Arus dibuka.
- **Putuskan** menghapus token lokal di perangkat itu saja; data di
  server dan bookmark lokal tidak disentuh.

## Yang disinkron, yang tidak

- **Bookmark saja** (`{title, url}`, cuma http/https).
- Riwayat, tab, sesi, pengaturan tampilan **belum** ikut. Tab
  privat/ember tidak pernah masuk sinkron dalam keadaan apa pun.
- Ekspor/impor file `arus-bookmarks.json` tetap ada buat cadangan
  manual (format v1 di bawah).

## Merge & konflik

Merge = gabungan lokal + server, dedupe berdasarkan URL persis.
Judul lokal menang; bookmark dari server yang belum ada ditambahkan.
**Sinkron tidak pernah menghapus bookmark lokal diam-diam.**

Penyimpanan server (Cloudflare KV) bersifat *eventual consistency*:
bookmark yang baru disinkron dari satu perangkat bisa butuh beberapa
detik (kadang sampai semenit) sebelum kelihatan di perangkat lain.
Sinkron lagi sesudahnya akan mengambilnya.

Konsekuensi jujurnya: **penghapusan belum menyebar antar perangkat.**
Bookmark yang dihapus di satu mesin bisa balik lagi dari server
karena mesin lain (atau server) masih menyimpannya. Perbaikan
sebenarnya butuh timestamp per item + penanda hapus (tombstone) di
format berikutnya; itu belum diimplementasikan, jadi jangan anggap
hapus-satu-hapus-semua sudah jalan.

## Keamanan, apa adanya

- Server **tidak menyimpan token mentah**: kunci penyimpanannya
  SHA-256 dari token. Token sesi Google juga cuma disimpan
  hash-nya; yang disimpan apa adanya cuma `sub` + email akun
  buat memetakan sesi ke data bookmarknya.
- Scope Google yang diminta cuma `openid email profile`:
  Arus tidak bisa membaca Gmail/Drive/kontak.
- Tapi isi bookmark di server **tidak terenkripsi end-to-end**:
  server menyimpan daftar bookmark apa adanya di KV Cloudflare.
  Siapa pun yang tahu token bisa membaca dan menimpa daftar itu,
  jadi perlakukan token seperti password.
- Batas server: payload maks 512 KB per kiriman; tier gratis
  Cloudflare (100 ribu request/hari, 1.000 tulis KV/hari) jauh di
  atas kebutuhan bookmark pribadi. Lewat batas, sinkron gagal sampai
  reset harian, tidak ditagih.
- File ekspor manual juga tidak terenkripsi — perlakukan seperti
  file pribadi biasa.

Enkripsi end-to-end (passphrase yang tidak pernah dikirim ke server)
masih rencana masa depan, belum ada. Jangan klaim sebaliknya.

## Format ekspor v1 (cadangan manual)

```json
{
  "format": "arus-bookmarks",
  "version": 1,
  "exported_at": "2026-12-26T07:04:36Z",
  "bookmarks": [
    { "title": "contoh", "url": "https://contoh.com/" }
  ]
}
```

- `format` wajib persis `arus-bookmarks`; file lain ditolak dengan
  pesan jelas di UI.
- `version` saat ini `1`. File versi lebih baru ditolak ("update arus
  dulu"), bukan ditebak isinya.
- Impor merge dedupe per URL, cuma http/https, tidak menghapus yang
  sudah ada — sama seperti merge sinkron.
