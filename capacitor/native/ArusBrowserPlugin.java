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
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;

import com.getcapacitor.JSObject;
import com.getcapacitor.Plugin;
import com.getcapacitor.PluginCall;
import com.getcapacitor.PluginMethod;
import com.getcapacitor.annotation.CapacitorPlugin;

import java.util.HashMap;
import java.util.Map;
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
    private String activeId = null;
    private int topInsetPx = 0;
    private ValueCallback<Uri[]> fileCallback = null;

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

    private WebView makeWebView(final String id) {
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
        CookieManager.getInstance().setAcceptThirdPartyCookies(wv, true);

        wv.setWebViewClient(new WebViewClient() {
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
                // target=_blank / window.open -> tab baru beneran
                String newId = UUID.randomUUID().toString();
                WebView child = makeWebView(newId);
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
        getActivity().runOnUiThread(() -> {
            topInsetPx = dp(top);
            for (WebView wv : tabs.values()) layout(wv);
        });
        call.resolve();
    }

    @PluginMethod
    public void createTab(PluginCall call) {
        String id = call.getString("id");
        String url = call.getString("url", "about:blank");
        if (id == null) { call.reject("id kosong"); return; }
        getActivity().runOnUiThread(() -> {
            WebView wv = tabs.get(id);
            if (wv == null) {
                wv = makeWebView(id);
                tabs.put(id, wv);
                root().addView(wv);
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
