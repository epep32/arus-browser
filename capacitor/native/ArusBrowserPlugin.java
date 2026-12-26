package id.epep32.arus.capacitor;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Bitmap;
import android.net.Uri;
import android.os.Message;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.CookieManager;
import android.webkit.DownloadListener;
import android.webkit.URLUtil;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;

import com.getcapacitor.JSObject;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;

import java.io.ByteArrayInputStream;
import java.util.Arrays;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import java.util.UUID;

/**
 * Plugin browser native buat Arus versi Capacitor.
 *
 * Shell (toolbar, tab strip, halaman awal) adalah UI HTML Capacitor.
 * Setiap tab adalah android.webkit.WebView asli yang ditempel ke activity,
 * di bawah area toolbar shell (offset atas diatur dari JS lewat setInset).
 * Karena situs dimuat di WebView native, bukan iframe, situs yang menolak
 * di-iframe (X-Frame-Options) tetap bisa dibuka, dan multi-tab beneran:
 * satu WebView per tab, yang tidak aktif disembunyikan.
 */
@CapacitorPlugin(name = "ArusBrowser")
public class ArusBrowserPlugin extends Plugin {

    private static final int FILE_CHOOSER_REQUEST = 4711;

    private final Map<String, WebView> tabs = new HashMap<>();
    private final Set<String> privateTabIds = new HashSet<>();
    private String activeId = null;
    private int topInsetPx = 0;
    private int bottomInsetPx = 0;
    private ValueCallback<Uri[]> fileCallback = null;
    // dibaca dari thread jaringan WebView, ditulis dari plugin method
    private volatile boolean adblockEnabled = true;

    /**
     * Domain iklan/tracker yang request-nya diblokir di jaringan
     * (shouldInterceptRequest). Hanya domain iklan/tracker murni —
     * domain fungsional (google.com, youtube.com, facebook.com, dst)
     * sengaja tidak masuk, jadi iklan yang nempel di domain situsnya
     * sendiri (mis. iklan YouTube) memang tidak terblokir.
     * Host cocok kalau sama persis atau subdomain dari domain ini.
     */
    private static final Set<String> BLOCKED_DOMAINS = new HashSet<>(Arrays.asList(
            "doubleclick.net", "googlesyndication.com", "googleadservices.com",
            "adnxs.com", "taboola.com", "outbrain.com", "criteo.com",
            "amazon-adsystem.com", "connect.facebook.net",
            "google-analytics.com", "googletagmanager.com", "hotjar.com",
            "mixpanel.com", "segment.com", "segment.io", "amplitude.com",
            "fullstory.com", "clarity.ms", "scorecardresearch.com",
            "quantserve.com", "quantcount.com", "adsrvr.org",
            "pubmatic.com", "rubiconproject.com", "openx.net",
            "smartadserver.com", "sharethrough.com", "teads.tv",
            "mgid.com", "revcontent.com", "adroll.com", "bidswitch.net",
            "casalemedia.com", "lijit.com", "gumgum.com", "media.net",
            "propellerads.com", "popads.net", "exoclick.com",
            "adsterra.com", "onesignal.com", "appsflyer.com",
            "adjust.com", "branch.io", "unityads.unity3d.com",
            "applovin.com", "chartboost.com", "vungle.com", "inmobi.com",
            "smaato.net", "flurry.com", "moatads.com", "doubleverify.com",
            "adsafeprotected.com", "serving-sys.com", "demdex.net",
            "omtrdc.net", "krxd.net", "bluekai.com", "mathtag.com",
            "rlcdn.com", "everesttech.net", "ads.yahoo.com",
            "advertising.com", "yieldmo.com", "33across.com",
            "indexww.com", "triplelift.com", "sovrn.com", "conversantmedia.com",
            "zedo.com", "adform.net", "criteo.net", "taboolasyndication.com"
    ));

    private static boolean isBlockedHost(String host) {
        if (host == null) return false;
        String h = host.toLowerCase();
        for (String domain : BLOCKED_DOMAINS) {
            if (h.equals(domain) || h.endsWith("." + domain)) return true;
        }
        return false;
    }

    private FrameLayout root() {
        Activity a = getActivity();
        return (FrameLayout) a.findViewById(android.R.id.content);
    }

    private int dp(double v) {
        float density = getContext().getResources().getDisplayMetrics().density;
        return Math.round((float) v * density);
    }

    private void layout(WebView wv) {
        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT);
        lp.topMargin = topInsetPx;
        lp.bottomMargin = bottomInsetPx;
        wv.setLayoutParams(lp);
    }

    private void emitState(String id, WebView wv) {
        JSObject data = new JSObject();
        data.put("id", id);
        data.put("url", wv.getUrl() == null ? "" : wv.getUrl());
        data.put("title", wv.getTitle() == null ? "" : wv.getTitle());
        data.put("canGoBack", wv.canGoBack());
        data.put("canGoForward", wv.canGoForward());
        notifyListeners("tabState", data);
    }

    private WebView makeWebView(final String id, final boolean isPrivate) {
        WebView wv = new WebView(getContext());
        WebSettings s = wv.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setDatabaseEnabled(true);
        s.setLoadWithOverviewMode(true);
        s.setUseWideViewPort(true);
        s.setBuiltInZoomControls(true);
        s.setDisplayZoomControls(false);
        s.setSupportMultipleWindows(true);
        s.setJavaScriptCanOpenWindowsAutomatically(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setMixedContentMode(WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE);
        // tab privat: cookie pihak ketiga dimatikan. Catatan jujur:
        // cookie/storage WebView Android tetap berbagi antar tab (satu
        // profil), jadi ini bukan profil terpisah kayak incognito Chrome.
        CookieManager.getInstance().setAcceptThirdPartyCookies(wv, !isPrivate);

        wv.setWebViewClient(new WebViewClient() {
            @Override
            public WebResourceResponse shouldInterceptRequest(
                    WebView view, WebResourceRequest request) {
                // blokir iklan/tracker di jaringan: request ke domain
                // daftar hitam dibalas kosong, halaman utamanya sendiri
                // (main frame) tidak pernah diblokir.
                if (adblockEnabled && !request.isForMainFrame()
                        && isBlockedHost(request.getUrl().getHost())) {
                    return new WebResourceResponse(
                            "text/plain", "utf-8",
                            new ByteArrayInputStream(new byte[0]));
                }
                return null;
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                String url = request.getUrl().toString();
                if (url.startsWith("http://") || url.startsWith("https://")
                        || url.startsWith("about:") || url.startsWith("data:")) {
                    return false;
                }
                // skema lain (tel:, mailto:, intent:, whatsapp:, dst) lempar ke aplikasi luar
                try {
                    Intent intent = url.startsWith("intent:")
                            ? Intent.parseUri(url, Intent.URI_INTENT_SCHEME)
                            : new Intent(Intent.ACTION_VIEW, Uri.parse(url));
                    intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    getContext().startActivity(intent);
                } catch (Exception ignored) {
                }
                return true;
            }

            @Override
            public void onPageStarted(WebView view, String url, Bitmap favicon) {
                JSObject data = new JSObject();
                data.put("id", id);
                data.put("url", url == null ? "" : url);
                data.put("loading", true);
                notifyListeners("tabLoading", data);
                emitState(id, view);
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                JSObject data = new JSObject();
                data.put("id", id);
                data.put("url", url == null ? "" : url);
                data.put("loading", false);
                notifyListeners("tabLoading", data);
                emitState(id, view);
            }

            @Override
            public void doUpdateVisitedHistory(WebView view, String url, boolean isReload) {
                emitState(id, view);
            }

            @Override
            public void onReceivedError(WebView view, WebResourceRequest request,
                                        WebResourceError error) {
                if (request.isForMainFrame()) {
                    JSObject data = new JSObject();
                    data.put("id", id);
                    data.put("url", request.getUrl().toString());
                    data.put("message", String.valueOf(error.getDescription()));
                    notifyListeners("tabError", data);
                }
            }
        });

        wv.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onReceivedTitle(WebView view, String title) {
                emitState(id, view);
            }

            @Override
            public void onProgressChanged(WebView view, int progress) {
                JSObject data = new JSObject();
                data.put("id", id);
                data.put("progress", progress);
                notifyListeners("tabProgress", data);
            }

            @Override
            public boolean onCreateWindow(WebView view, boolean isDialog,
                                          boolean isUserGesture, Message resultMsg) {
                // target=_blank / window.open -> tab baru beneran;
                // tab anak mewarisi status privat tab induknya
                String newId = UUID.randomUUID().toString();
                boolean childPrivate = privateTabIds.contains(id);
                if (childPrivate) privateTabIds.add(newId);
                WebView child = makeWebView(newId, childPrivate);
                tabs.put(newId, child);
                getActivity().runOnUiThread(() -> {
                    layout(child);
                    child.setVisibility(View.GONE);
                    root().addView(child);
                });
                WebView.WebViewTransport transport =
                        (WebView.WebViewTransport) resultMsg.obj;
                transport.setWebView(child);
                resultMsg.sendToTarget();
                JSObject data = new JSObject();
                data.put("id", newId);
                notifyListeners("tabCreated", data);
                return true;
            }

            @Override
            public boolean onShowFileChooser(WebView view,
                                             ValueCallback<Uri[]> callback,
                                             FileChooserParams params) {
                if (fileCallback != null) fileCallback.onReceiveValue(null);
                fileCallback = callback;
                try {
                    Intent intent = params.createIntent();
                    getActivity().startActivityForResult(intent, FILE_CHOOSER_REQUEST);
                    return true;
                } catch (Exception e) {
                    fileCallback = null;
                    return false;
                }
            }
        });

        wv.setDownloadListener(new DownloadListener() {
            @Override
            public void onDownloadStart(String url, String userAgent,
                                        String contentDisposition, String mimeType,
                                        long contentLength) {
                // unduhan dilempar ke pengelola unduhan / aplikasi luar Android
                try {
                    Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
                    intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
                    getContext().startActivity(intent);
                } catch (Exception ignored) {
                }
                JSObject data = new JSObject();
                data.put("id", id);
                data.put("url", url);
                data.put("filename", URLUtil.guessFileName(url, contentDisposition, mimeType));
                notifyListeners("tabDownload", data);
            }
        });

        layout(wv);
        wv.setVisibility(View.GONE);
        return wv;
    }

    private void showOnly(String id) {
        activeId = id;
        for (Map.Entry<String, WebView> e : tabs.entrySet()) {
            e.getValue().setVisibility(e.getKey().equals(id) ? View.VISIBLE : View.GONE);
        }
        WebView wv = tabs.get(id);
        if (wv != null) {
            wv.bringToFront();
            wv.requestFocus();
        }
    }

    @PluginMethod
    public void setInset(PluginCall call) {
        double top = call.getDouble("top", 0.0);
        double bottom = call.getDouble("bottom", 0.0);
        getActivity().runOnUiThread(() -> {
            topInsetPx = dp(top);
            bottomInsetPx = dp(bottom);
            for (WebView wv : tabs.values()) layout(wv);
        });
        call.resolve();
    }

    @PluginMethod
    public void setAdblock(PluginCall call) {
        Boolean enabled = call.getBoolean("enabled", true);
        adblockEnabled = enabled == null || enabled;
        call.resolve();
    }

    /** Buka URL di browser sistem (login Google harus di sana). */
    @PluginMethod
    public void openExternal(PluginCall call) {
        String url = call.getString("url", "");
        if (url == null || !(url.startsWith("https://") || url.startsWith("http://"))) {
            call.reject("url tidak valid");
            return;
        }
        getActivity().runOnUiThread(() -> {
            try {
                Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
                getActivity().startActivity(intent);
                call.resolve();
            } catch (Exception e) {
                call.reject("tidak ada browser sistem buat membuka login");
            }
        });
    }

    /**
     * Unduh apk update dari rilis resmi arus-browser lalu buka
     * installer Android. Hanya dipanggil sesudah pengguna mengetuk
     * tombol "unduh & pasang" di banner update; tidak ada unduh
     * diam-diam. URL di luar repo resmi ditolak, ukuran dicek
     * terhadap ukuran aset rilis sebelum installer dibuka.
     */
    @PluginMethod
    public void downloadUpdate(PluginCall call) {
        String url = call.getString("url", "");
        long expectedSize = call.getLong("size", 0L);
        if (url == null || !(url.startsWith(
                "https://github.com/epep32/arusin-browser/releases/download/")
                || url.startsWith(
                "https://github.com/epep32/arus-browser/releases/download/"))
                || !url.endsWith("Arus-Browser-Capacitor.apk")) {
            call.reject("url update tidak valid");
            return;
        }
        new Thread(() -> {
            java.io.File tujuan = new java.io.File(
                    getContext().getCacheDir(), "Arus-Browser-Capacitor.apk");
            try {
                java.net.HttpURLConnection conn = (java.net.HttpURLConnection)
                        new java.net.URL(url).openConnection();
                conn.setConnectTimeout(15000);
                conn.setReadTimeout(60000);
                conn.setRequestProperty("User-Agent", "ArusBrowser-Update");
                // GitHub menjawab 302 ke penyimpanan aset; ikuti manual
                // biar host tujuan tetap https.
                int kode = conn.getResponseCode();
                if (kode >= 300 && kode < 400) {
                    String lokasi = conn.getHeaderField("Location");
                    conn.disconnect();
                    if (lokasi == null || !lokasi.startsWith("https://")) {
                        call.reject("unduh update gagal (redirect aneh)");
                        return;
                    }
                    conn = (java.net.HttpURLConnection)
                            new java.net.URL(lokasi).openConnection();
                    conn.setConnectTimeout(15000);
                    conn.setReadTimeout(60000);
                    conn.setRequestProperty("User-Agent", "ArusBrowser-Update");
                    kode = conn.getResponseCode();
                }
                if (kode != 200) {
                    call.reject("unduh update gagal (HTTP " + kode + ")");
                    return;
                }
                long done = 0;
                try (java.io.InputStream in = conn.getInputStream();
                     java.io.FileOutputStream out =
                             new java.io.FileOutputStream(tujuan)) {
                    byte[] buf = new byte[64 * 1024];
                    int n;
                    while ((n = in.read(buf)) > 0) {
                        out.write(buf, 0, n);
                        done += n;
                    }
                }
                if (expectedSize > 0 && done != expectedSize) {
                    //noinspection ResultOfMethodCallIgnored
                    tujuan.delete();
                    call.reject("unduhan update tidak utuh, coba lagi ya");
                    return;
                }
                getActivity().runOnUiThread(() -> {
                    try {
                        android.net.Uri uri = androidx.core.content.FileProvider
                                .getUriForFile(getContext(),
                                        getContext().getPackageName() + ".fileprovider",
                                        tujuan);
                        Intent intent = new Intent(Intent.ACTION_VIEW);
                        intent.setDataAndType(uri,
                                "application/vnd.android.package-archive");
                        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION
                                | Intent.FLAG_ACTIVITY_NEW_TASK);
                        getActivity().startActivity(intent);
                        call.resolve();
                    } catch (Exception e) {
                        call.reject("apk terunduh tapi installer tidak bisa dibuka: "
                                + e.getMessage());
                    }
                });
            } catch (Exception e) {
                call.reject("unduh update gagal: " + e.getMessage());
            }
        }).start();
    }

    @PluginMethod
    public void createTab(PluginCall call) {
        String id = call.getString("id");
        String url = call.getString("url", "about:blank");
        Boolean priv = call.getBoolean("private", false);
        final boolean isPrivate = priv != null && priv;
        if (id == null) { call.reject("id kosong"); return; }
        getActivity().runOnUiThread(() -> {
            if (isPrivate) privateTabIds.add(id);
            else privateTabIds.remove(id);
            WebView wv = tabs.get(id);
            if (wv == null) {
                wv = makeWebView(id, isPrivate);
                tabs.put(id, wv);
                root().addView(wv);
            } else {
                CookieManager.getInstance()
                        .setAcceptThirdPartyCookies(wv, !isPrivate);
            }
            if (url != null && !url.isEmpty() && !"about:blank".equals(url)) {
                wv.loadUrl(url);
            }
            call.resolve();
        });
    }

    @PluginMethod
    public void activateTab(PluginCall call) {
        String id = call.getString("id");
        getActivity().runOnUiThread(() -> {
            showOnly(id);
            WebView wv = tabs.get(id);
            if (wv != null) emitState(id, wv);
            call.resolve();
        });
    }

    @PluginMethod
    public void hideAll(PluginCall call) {
        getActivity().runOnUiThread(() -> {
            activeId = null;
            for (WebView wv : tabs.values()) wv.setVisibility(View.GONE);
            call.resolve();
        });
    }

    @PluginMethod
    public void closeTab(PluginCall call) {
        String id = call.getString("id");
        getActivity().runOnUiThread(() -> {
            privateTabIds.remove(id);
            WebView wv = tabs.remove(id);
            if (wv != null) {
                root().removeView(wv);
                wv.stopLoading();
                wv.destroy();
            }
            if (id != null && id.equals(activeId)) activeId = null;
            call.resolve();
        });
    }

    @PluginMethod
    public void navigate(PluginCall call) {
        String id = call.getString("id");
        String url = call.getString("url", "");
        getActivity().runOnUiThread(() -> {
            WebView wv = tabs.get(id);
            if (wv != null && url != null && !url.isEmpty()) wv.loadUrl(url);
            call.resolve();
        });
    }

    @PluginMethod
    public void goBack(PluginCall call) {
        WebView wv = tabs.get(call.getString("id"));
        getActivity().runOnUiThread(() -> {
            if (wv != null && wv.canGoBack()) wv.goBack();
            call.resolve();
        });
    }

    @PluginMethod
    public void goForward(PluginCall call) {
        WebView wv = tabs.get(call.getString("id"));
        getActivity().runOnUiThread(() -> {
            if (wv != null && wv.canGoForward()) wv.goForward();
            call.resolve();
        });
    }

    @PluginMethod
    public void reload(PluginCall call) {
        WebView wv = tabs.get(call.getString("id"));
        getActivity().runOnUiThread(() -> {
            if (wv != null) wv.reload();
            call.resolve();
        });
    }

    @PluginMethod
    public void stop(PluginCall call) {
        WebView wv = tabs.get(call.getString("id"));
        getActivity().runOnUiThread(() -> {
            if (wv != null) wv.stopLoading();
            call.resolve();
        });
    }

    @Override
    protected void handleOnActivityResult(int requestCode, int resultCode, Intent data) {
        super.handleOnActivityResult(requestCode, resultCode, data);
        if (requestCode == FILE_CHOOSER_REQUEST && fileCallback != null) {
            Uri[] results = null;
            if (resultCode == Activity.RESULT_OK && data != null) {
                if (data.getClipData() != null) {
                    int count = data.getClipData().getItemCount();
                    results = new Uri[count];
                    for (int i = 0; i < count; i++) {
                        results[i] = data.getClipData().getItemAt(i).getUri();
                    }
                } else if (data.getData() != null) {
                    results = new Uri[]{data.getData()};
                }
            }
            fileCallback.onReceiveValue(results);
            fileCallback = null;
        }
    }
}
