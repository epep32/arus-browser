#!/usr/bin/env python3
"""Bikin ikon PNG 512x512 (gelombang arus) pakai stdlib saja, tanpa Pillow.
Dijalankan di CI sebelum build, karena repo ini isinya file teks semua."""
import math
import os
import struct
import zlib

S = 512
rows = []
for y in range(S):
    row = bytearray()
    for x in range(S):
        # latar gradien biru gelap
        t = y / S
        r = int(11 + 10 * t)
        g = int(18 + 40 * t)
        b = int(32 + 55 * t)
        # tiga gelombang sinus terang
        for i, (amp, base, tebal) in enumerate([(46, 0.42, 15), (40, 0.56, 13), (34, 0.69, 11)]):
            pusat = S * base + amp * math.sin((x / S) * math.pi * 2 + i * 0.9)
            if abs(y - pusat) < tebal:
                r, g, b = (56, 182, 211) if i == 0 else (24, 153, 194) if i == 1 else (14, 116, 144)
        # sudut membulat: transparan di luar radius
        rad = 96
        cx = min(x, S - 1 - x)
        cy = min(y, S - 1 - y)
        alpha = 255
        if cx < rad and cy < rad and (rad - cx) ** 2 + (rad - cy) ** 2 > rad * rad:
            alpha = 0
        row += bytes((r, g, b, alpha))
    rows.append(b"\x00" + bytes(row))

def chunk(jenis, data):
    c = struct.pack(">I", len(data)) + jenis + data
    return c + struct.pack(">I", zlib.crc32(jenis + data) & 0xFFFFFFFF)

png = b"\x89PNG\r\n\x1a\n"
png += chunk(b"IHDR", struct.pack(">IIBBBBB", S, S, 8, 6, 0, 0, 0))
png += chunk(b"IDAT", zlib.compress(b"".join(rows), 9))
png += chunk(b"IEND", b"")

tujuan = os.path.join(os.path.dirname(__file__), "..", "src-tauri", "icons", "icon.png")
os.makedirs(os.path.dirname(tujuan), exist_ok=True)
with open(tujuan, "wb") as f:
    f.write(png)
print("ikon ditulis:", os.path.normpath(tujuan), len(png), "byte")

# Ikon .ico buat Windows (tauri-build membutuhkannya): ICO berisi PNG yang sama.
ico = struct.pack("<HHH", 0, 1, 1)
ico += struct.pack("<BBBBHHII", 0, 0, 0, 0, 1, 32, len(png), 6 + 16)
ico += png
tujuan_ico = os.path.join(os.path.dirname(tujuan), "icon.ico")
with open(tujuan_ico, "wb") as f:
    f.write(ico)
print("ikon ico ditulis:", os.path.normpath(tujuan_ico), len(ico), "byte")
