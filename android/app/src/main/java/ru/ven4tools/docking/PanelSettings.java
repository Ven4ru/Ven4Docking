package ru.ven4tools.docking;

import android.webkit.WebSettings;

/** Shared by the launcher and the offline WebView rendering test. */
final class PanelSettings {
    private PanelSettings() { }

    static void apply(android.webkit.WebView view, boolean software) {
        if (software) view.setLayerType(android.view.View.LAYER_TYPE_SOFTWARE, null);
        WebSettings s = view.getSettings();
        // Older system WebViews may fall back to a legacy charset for unlabelled responses.
        s.setDefaultTextEncodingName("UTF-8");
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setTextZoom(100);
        s.setCacheMode(WebSettings.LOAD_NO_CACHE);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
    }
}
