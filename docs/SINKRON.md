# Sinkron Arus — desain & status jujur

## Status sekarang: belum jalan

Sinkron akun Arus **belum ada**. Belum ada server, belum ada akun,
belum ada yang terkirim ke mana pun. Yang sudah jalan baru fondasinya:
ekspor/impor bookmark manual lewat file (tahap 1 di bawah), dan format
file-nya yang akan dipakai tahap-tahap berikutnya. Label di UI pun
sengaja ditulis "ekspor/impor bookmark (fondasi sinkron)", bukan
"sinkron", biar tidak menjanjikan yang belum ada.

## Format v1 (yang sudah dipakai ekspor/impor)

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
- `exported_at` ISO 8601 UTC, waktu file dibuat.
- `bookmarks` daftar `{title, url}`. Cuma `http://`/`https://` yang
  diekspor dan diimpor; impor merge dengan dedupe berdasarkan URL,
  jadi bookmark yang sudah ada tidak dobel dan tidak ada yang terhapus.

## Rencana bertahap

### Tahap 1 — ekspor/impor manual (sekarang, sudah jalan)

Di panel "sesuaikan arus": tombol **ekspor bookmark** menulis
`arus-bookmarks.json` ke folder Downloads, tombol **impor bookmark
arus** membaca file format v1 lalu merge dedupe. Pindah bookmark antar
mesin = bawa file-nya sendiri (flashdisk, chat, email, apa pun).
Tidak ada jaringan, tidak ada akun.

### Tahap 2 — sinkron lewat file terenkripsi di penyimpanan pilihan user

Arus menulis satu file sinkron terenkripsi end-to-end ke folder yang
dipilih user sendiri (misalnya folder yang sudah disinkronkan layanan
penyimpanan file milik user, atau folder bersama di jaringan lokal).
Arus tidak menyediakan penyimpanannya; user yang memilih dan menguasai
tempatnya. Kunci enkripsi diturunkan dari passphrase user (lihat
Keamanan), jadi penyimpanan cuma melihat file acak. Tahap ini belum
diimplementasikan; format file terenkripsinya belum ditetapkan.

### Tahap 3 — server kecil (butuh keputusan Alvino)

Sinkron beneran pakai akun butuh server: hosting, biaya jalan terus,
keamanan akun, dan tanggung jawab menyimpan data orang. Itu keputusan
produk + biaya buat Alvino, bukan yang bisa diputuskan sepihak di kode.
Kalau suatu hari dibuat, servernya dirancang tidak bisa membaca isi
(enkripsi end-to-end dari tahap 2 dipakai lagi, server cuma menyimpan
dan meneruskan blob terenkripsi per akun).

## Data yang disinkron (rencana urutan)

1. **Bookmark** — duluan, formatnya sudah ada (v1 di atas).
2. **Pengaturan tampilan** — tema, warna aksen, latar halaman awal.
   Kecil, tidak sensitif, enak buat verifikasi sinkron jalan.
3. **Riwayat TIDAK ikut secara default.** Riwayat itu data paling
   sensitif di browser; kalaupun suatu hari ditawarkan, harus opt-in
   eksplisit per perangkat, bukan bawaan. Tab privat/ember tidak
   pernah masuk sinkron dalam keadaan apa pun, sama seperti dia tidak
   masuk riwayat/session/bookmark sekarang.

## Konflik & merge

- Sekarang (v1): merge = gabungan, dedupe berdasarkan URL persis.
  Impor tidak pernah menghapus bookmark yang sudah ada. Judul yang
  sudah ada menang; judul dari file cuma dipakai buat bookmark baru.
- Nanti (format v2, belum ada): tiap bookmark perlu `added_at` dan
  `updated_at` (ISO 8601 UTC) plus penanda hapus (tombstone), supaya
  merge bisa last-write-wins per item: perubahan judul/hapus yang
  paling baru yang menang, bukan sekadar gabungan. Tanpa timestamp
  per item, penghapusan di satu mesin akan "hidup lagi" dari mesin
  lain — itu alasan v1 sengaja tidak pura-pura bisa sinkron dua arah.
  Ekspor v2 harus tetap bisa dibaca impor lama sebisa mungkin, atau
  versi dinaikkan dan UI lama menolak dengan pesan jelas seperti
  sekarang.

## Keamanan (prinsip buat tahap 2–3)

- Enkripsi **sebelum** upload/keluar mesin: plaintext bookmark tidak
  pernah meninggalkan perangkat.
- Kunci diturunkan dari passphrase user (KDF lambat semacam
  Argon2/scrypt + salt acak per akun/file). Passphrase tidak dikirim
  ke server dan tidak disimpan; lupa passphrase = data sinkron tidak
  bisa dibuka, termasuk oleh pembuat Arus. Itu harus dijelaskan ke
  user sebelum fitur dinyalakan, bukan sesudah.
- Server/penyimpanan tidak bisa membaca isi: yang disimpan cuma blob
  terenkripsi + metadata minimal (ukuran, waktu ubah). Nama bookmark,
  URL, dan judul tidak boleh muncul di log atau nama file.
- File ekspor manual tahap 1 **tidak terenkripsi** — isinya bookmark
  apa adanya, perlakukan seperti file pribadi biasa.
