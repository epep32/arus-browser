// Arus mobile: address bar overlay yang disuntikkan Rust ke setiap halaman
// (initialization script). Tauri mobile cuma punya satu webview, jadi
// toolbar-nya hidup di dalam halaman, bukan webview terpisah kayak desktop.
// Iframe tidak dipakai: banyak situs menolak di-iframe (X-Frame-Options).
(function () {
  "use strict";
  if (window.__ARUS_BAR__) return;
  window.__ARUS_BAR__ = true;

  var HOME = "https://tauri.localhost/start.html";
  var settings = window.__ARUS_SETTINGS__ || {};
  var dark = settings.theme !== "light";
  var accent = /^#[0-9a-fA-F]{6}$/.test(settings.accent || "")
    ? settings.accent
    : dark
      ? "#8ab4f8"
      : "#1a73e8";
  var C = dark
    ? { bg: "#202124", text: "#e8eaed", muted: "#9aa0a6", pill: "#303134", border: "#3c4043", hover: "rgba(232,234,237,.12)" }
    : { bg: "#ffffff", text: "#1f1f1f", muted: "#5f6368", pill: "#f0f4f9", border: "#dadce0", hover: "rgba(60,64,67,.10)" };

  // Normalisasi sama persis kayak normalize_input di Rust (desktop).
  function normalize(input) {
    var teks = (input || "").trim();
    if (!teks || teks === "arus://home") return HOME;
    if (/^https?:\/\//i.test(teks)) return teks;
    if (!/\s/.test(teks) && teks.indexOf(".") !== -1) return "https://" + teks;
    return "https://www.google.com/search?q=" + encodeURIComponent(teks).replace(/%20/g, "+");
  }
  function isHome() {
    return location.hostname === "tauri.localhost";
  }

  var ICONS = {
    back: '<svg viewBox="0 0 24 24" width="20" height="20" fill="currentColor"><path d="M20 11H7.83l5.59-5.59L12 4l-8 8 8 8 1.41-1.41L7.83 13H20v-2z"/></svg>',
    forward: '<svg viewBox="0 0 24 24" width="20" height="20" fill="currentColor"><path d="M12 4l-1.41 1.41L16.17 11H4v2h12.17l-5.58 5.59L12 20l8-8z"/></svg>',
    reload: '<svg viewBox="0 0 24 24" width="19" height="19" fill="currentColor"><path d="M17.65 6.35A8 8 0 1 0 19.73 14h-2.08a6 6 0 1 1-1.41-6.24L13 11h7V4z"/></svg>',
    home: '<svg viewBox="0 0 24 24" width="20" height="20" fill="currentColor"><path d="M10 20v-6h4v6h5v-8h3L12 3 2 12h3v8z"/></svg>',
    lock: '<svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor"><path d="M18 8h-1V6a5 5 0 0 0-10 0v2H6a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V10a2 2 0 0 0-2-2zm-6 9a2 2 0 1 1 0-4 2 2 0 0 1 0 4zm3.1-9H8.9V6a3.1 3.1 0 0 1 6.2 0v2z"/></svg>',
    search: '<svg viewBox="0 0 24 24" width="15" height="15" fill="currentColor"><path d="M15.5 14h-.79l-.28-.27a6.5 6.5 0 1 0-.7.7l.27.28v.79l5 4.99L20.49 19l-4.99-5zm-6 0A4.5 4.5 0 1 1 14 9.5 4.5 4.5 0 0 1 9.5 14z"/></svg>',
    hide: '<svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor"><path d="M7.41 15.41L12 10.83l4.59 4.58L18 14l-6-6-6 6z"/></svg>',
    show: '<svg viewBox="0 0 24 24" width="18" height="18" fill="currentColor"><path d="M7.41 8.59L12 13.17l4.59-4.58L18 10l-6 6-6-6z"/></svg>'
  };

  var host, root, bar, input, lockIcon, spacer, handle;
  var hidden = false;

  function build() {
    host = document.createElement("div");
    host.id = "arus-mobile-bar";
    host.style.cssText =
      "position:fixed;top:0;left:0;right:0;z-index:2147483647;margin:0;padding:0;border:0;";
    root = host.attachShadow({ mode: "open" });
    root.innerHTML =
      "<style>" +
      ":host{all:initial}" +
      "*{box-sizing:border-box;margin:0;padding:0;font-family:system-ui,Roboto,Arial,sans-serif}" +
      "#bar{display:flex;align-items:center;gap:2px;height:calc(56px + env(safe-area-inset-top,0px));" +
      "padding:env(safe-area-inset-top,0px) 6px 0;background:" + C.bg + ";color:" + C.text + ";" +
      "border-bottom:1px solid " + C.border + "}" +
      "button{flex:none;width:38px;height:38px;border:none;border-radius:50%;background:none;" +
      "color:" + C.text + ";display:flex;align-items:center;justify-content:center;cursor:pointer}" +
      "button:active{background:" + C.hover + "}" +
      "#pill{flex:1;min-width:0;display:flex;align-items:center;gap:7px;height:40px;" +
      "padding:0 14px;border-radius:999px;background:" + C.pill + ";color:" + C.muted + "}" +
      "#pill:focus-within{outline:2px solid " + accent + ";outline-offset:-2px}" +
      "#addr{flex:1;min-width:0;border:none;background:none;outline:none;color:" + C.text + ";" +
      "font-size:15px;font-family:inherit}" +
      "#addr::placeholder{color:" + C.muted + "}" +
      "#handle{position:fixed;top:calc(6px + env(safe-area-inset-top,0px));right:8px;width:34px;height:34px;" +
      "border-radius:50%;background:" + C.bg + ";color:" + C.muted + ";border:1px solid " + C.border + ";" +
      "display:none;align-items:center;justify-content:center;cursor:pointer;" +
      "box-shadow:0 1px 4px rgba(0,0,0,.25)}" +
      "</style>" +
      '<div id="bar">' +
      '<button id="back" title="back" aria-label="back">' + ICONS.back + "</button>" +
      '<button id="forward" title="forward" aria-label="forward">' + ICONS.forward + "</button>" +
      '<button id="reload" title="reload" aria-label="reload">' + ICONS.reload + "</button>" +
      '<button id="home" title="halaman awal" aria-label="halaman awal">' + ICONS.home + "</button>" +
      '<form id="pill"><span id="lock">' + ICONS.lock + "</span>" +
      '<input id="addr" type="text" inputmode="url" autocomplete="off" autocapitalize="off" ' +
      'spellcheck="false" placeholder="telusuri atau ketik url" aria-label="alamat"></form>' +
      '<button id="hide" title="sembunyikan bar" aria-label="sembunyikan bar">' + ICONS.hide + "</button>" +
      "</div>" +
      '<button id="handle" title="tampilkan bar" aria-label="tampilkan bar">' + ICONS.show + "</button>";

    bar = root.getElementById("bar");
    input = root.getElementById("addr");
    lockIcon = root.getElementById("lock");
    handle = root.getElementById("handle");

    root.getElementById("back").onclick = function () { history.back(); };
    root.getElementById("forward").onclick = function () { history.forward(); };
    root.getElementById("reload").onclick = function () { location.reload(); };
    root.getElementById("home").onclick = function () { if (!isHome()) location.href = HOME; };
    root.getElementById("hide").onclick = function () { setHidden(true); };
    handle.onclick = function () { setHidden(false); };
    root.getElementById("pill").addEventListener("submit", function (e) {
      e.preventDefault();
      var target = normalize(input.value);
      input.blur();
      if (target !== location.href) location.href = target;
    });
    input.addEventListener("focus", function () { input.select(); });

    spacer = document.createElement("div");
    spacer.id = "arus-mobile-bar-spacer";
    spacer.style.cssText =
      "height:calc(56px + env(safe-area-inset-top,0px));margin:0;padding:0;border:0;flex:none;";
  }

  function setHidden(v) {
    hidden = v;
    if (bar) bar.style.display = v ? "none" : "flex";
    if (handle) handle.style.display = v ? "flex" : "none";
    if (spacer) spacer.style.display = v ? "none" : "block";
  }

  function syncUrl() {
    if (!input || root.activeElement === input) return;
    var shown = isHome() ? "" : location.href;
    if (input.value !== shown) input.value = shown;
    lockIcon.innerHTML = location.protocol === "https:" && !isHome() ? ICONS.lock : ICONS.search;
  }

  function mount() {
    if (!document.body) return;
    if (!host) build();
    // Situs kadang membersihkan body; pasang lagi kalau bar-nya hilang.
    if (!document.getElementById("arus-mobile-bar")) {
      document.body.insertBefore(spacer, document.body.firstChild);
      document.body.appendChild(host);
      setHidden(hidden);
    }
    syncUrl();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", mount);
  } else {
    mount();
  }
  // Navigasi SPA tidak me-load ulang halaman: sinkronkan URL + jaga bar tetap ada.
  setInterval(mount, 700);
})();
