// Arus Browser — toolbar melayang yang disuntikkan Rust ke setiap halaman.
(function () {
  "use strict";
  var host = location.hostname;
  // Halaman awal lokal (tauri.localhost / localhost) sudah punya UI sendiri.
  if (host === "tauri.localhost" || host === "localhost" || host === "127.0.0.1") return;
  if (window.__arusToolbar) return;
  window.__arusToolbar = true;

  function tujuan(teks) {
    teks = (teks || "").trim();
    if (!teks) return null;
    if (/^https?:\/\//i.test(teks)) return teks;
    if (!/\s/.test(teks) && /\./.test(teks)) return "https://" + teks;
    return "https://www.google.com/search?q=" + encodeURIComponent(teks);
  }

  function pasang() {
    if (!document.body) return;
    if (document.getElementById("arus-bar")) return;

    var bar = document.createElement("div");
    bar.id = "arus-bar";
    bar.setAttribute("style", [
      "position:fixed", "top:0", "left:0", "right:0", "height:48px",
      "display:flex", "align-items:center", "gap:6px", "padding:6px 10px",
      "background:rgba(11,18,32,.96)", "z-index:2147483647",
      "font-family:system-ui,'Segoe UI',Roboto,sans-serif",
      "box-shadow:0 2px 10px rgba(0,0,0,.35)", "box-sizing:border-box"
    ].join(";"));

    function tombol(label, judul, aksi) {
      var b = document.createElement("button");
      b.textContent = label;
      b.title = judul;
      b.setAttribute("style", [
        "flex:0 0 auto", "width:36px", "height:36px", "border:none",
        "border-radius:10px", "background:rgba(255,255,255,.09)", "color:#e8f1fb",
        "font-size:17px", "cursor:pointer", "line-height:1"
      ].join(";"));
      b.addEventListener("click", aksi);
      return b;
    }

    var alamat = document.createElement("input");
    alamat.id = "arus-alamat";
    alamat.type = "text";
    alamat.value = location.href === "about:blank" ? "" : location.href;
    alamat.placeholder = "ketik alamat atau kata kunci, lalu enter";
    alamat.setAttribute("style", [
      "flex:1 1 auto", "min-width:0", "height:36px", "padding:0 16px",
      "border:1px solid #2c4a6b", "border-radius:999px",
      "background:rgba(255,255,255,.08)", "color:#fff", "font-size:14px",
      "outline:none", "box-sizing:border-box"
    ].join(";"));
    alamat.addEventListener("keydown", function (e) {
      if (e.key === "Enter") {
        var url = tujuan(alamat.value);
        if (url) location.href = url;
      }
      e.stopPropagation();
    });
    alamat.addEventListener("focus", function () { alamat.select(); });

    bar.appendChild(tombol("←", "back (alt+←)", function () { history.back(); }));
    bar.appendChild(tombol("→", "forward (alt+→)", function () { history.forward(); }));
    bar.appendChild(tombol("⟳", "reload (ctrl+r)", function () { location.reload(); }));
    bar.appendChild(tombol("⌂", "halaman awal (ctrl+t)", function () { location.href = "about:blank"; }));
    bar.appendChild(alamat);
    document.body.appendChild(bar);

    // Geser isi halaman ke bawah supaya tidak ketutup toolbar.
    var spacer = document.createElement("div");
    spacer.setAttribute("style", "height:48px");
    document.body.insertBefore(spacer, document.body.firstChild);

    // Di about:blank, gambar halaman awal sederhana.
    if (location.href === "about:blank") {
      document.title = "Arus";
      var awal = document.createElement("div");
      awal.setAttribute("style", [
        "min-height:calc(100vh - 48px)", "display:flex", "flex-direction:column",
        "align-items:center", "justify-content:center", "gap:14px",
        "background:linear-gradient(160deg,#0b1220,#10233f 55%,#0e3a4d)",
        "color:#e8f1fb", "font-family:system-ui,'Segoe UI',Roboto,sans-serif",
        "text-align:center", "padding:24px", "box-sizing:border-box"
      ].join(";"));
      awal.innerHTML =
        '<div style="font-size:64px;line-height:1">🌊</div>' +
        '<div style="font-size:38px;letter-spacing:6px;font-weight:700">ARUS</div>' +
        '<div style="color:#9db8d2;font-size:15px">ketik alamat atau kata kunci di kolom atas, lalu enter</div>';
      document.body.appendChild(awal);
      alamat.focus();
    }
  }

  document.addEventListener("keydown", function (e) {
    var k = (e.key || "").toLowerCase();
    if ((e.ctrlKey || e.metaKey) && (k === "l" || k === "k")) {
      e.preventDefault();
      var a = document.getElementById("arus-alamat");
      if (a) { a.focus(); a.select(); }
    } else if (e.altKey && e.key === "ArrowLeft") {
      e.preventDefault(); history.back();
    } else if (e.altKey && e.key === "ArrowRight") {
      e.preventDefault(); history.forward();
    } else if (((e.ctrlKey || e.metaKey) && k === "r") || e.key === "F5") {
      e.preventDefault(); location.reload();
    } else if ((e.ctrlKey || e.metaKey) && k === "t") {
      e.preventDefault(); location.href = "about:blank";
    }
  }, true);

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", pasang);
  } else {
    pasang();
  }
})();
