package ru.ven4tools.docking;

import android.app.Activity;
import android.os.Bundle;
import android.view.View;
import android.util.Log;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.io.ByteArrayInputStream;
import java.io.IOException;

/** Offline only: no INTERNET permission, no PC credentials, no JavaScript bridge. */
public final class RenderTest extends Activity {
    // Execute from Java so expected strings do not share the page's encoding fallback.
    private static final String CHECK = "(function(){"
            + "if(document.characterSet.toUpperCase()!=='UTF-8')return 'charset '+document.characterSet;"
            + "var rows=[['.sv-hd .nm','Сайт'],['.al .nm','Сервер «Сайт» не отвечает'],"
            + "['.nt .ttl','Новый отчёт № 7'],['.nt .txt','Пыть-Ях · Ёжик — 25 °C']];"
            + "for(var i=0;i<rows.length;i++){var sel=rows[i][0],el=document.querySelector(sel);"
            + "if(!el)return 'missing '+sel;"
            + "if(el.textContent!==rows[i][1])return sel+' text: '+el.textContent;"
            + "var r=el.getBoundingClientRect();"
            + "if(!r.width||!r.height||r.right<=0||r.bottom<=0||r.left>=innerWidth||r.top>=innerHeight)"
            + "return 'not visible '+sel;}"
            + "return 'PASS';})()";

    // DOM metrics alone can pass while the GPU presents a blank surface.
    private void checkPixels(WebView view) {
        if (android.os.Build.VERSION.SDK_INT < 26) {
            Log.i("V4Render", "DOM PASS; check screenshot manually");
            return;
        }
        android.graphics.Bitmap image = android.graphics.Bitmap.createBitmap(480, 240, android.graphics.Bitmap.Config.ARGB_8888);
        try {
            android.view.PixelCopy.request(getWindow(), image, result -> {
                // Both halves of this dark fixture contain light text.
                int left = 0, right = 0;
                for (int y = 0; y < image.getHeight(); y++) {
                    for (int x = 0; x < image.getWidth(); x++) {
                        if (android.graphics.Color.green(image.getPixel(x, y)) > 105) {
                            if (x < 240) left++; else right++;
                        }
                    }
                }
                image.recycle();
                if (result == android.view.PixelCopy.SUCCESS && left > 40 && right > 40) Log.i("V4Render", "PASS");
                else Log.e("V4Render", "FAIL pixels " + result + " left=" + left + " right=" + right);
            }, view.getHandler());
        } catch (IllegalArgumentException ex) {
            image.recycle();
            Log.e("V4Render", "FAIL no surface", ex);
        }
    }

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        WebView view = new WebView(this);
        PanelSettings.apply(view, getIntent().getBooleanExtra("software", false));
        view.setSystemUiVisibility(View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY |
                View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_FULLSCREEN);
        view.setWebViewClient(new WebViewClient() {
            @Override public void onPageFinished(WebView v, String url) {
                v.postDelayed(() -> v.evaluateJavascript(CHECK, result -> {
                    if ("\"PASS\"".equals(result)) checkPixels(v);
                    else Log.e("V4Render", "FAIL " + result);
                }), 1000);
            }

            @Override public WebResourceResponse shouldInterceptRequest(WebView v, WebResourceRequest req) {
                String path = req.getUrl().getPath();
                try {
                    String mime = path.endsWith(".js") ? "text/javascript" :
                            path.endsWith(".html") ? "text/html" : "image/png";
                    return new WebResourceResponse(mime, null, getAssets().open(path.substring(1)));
                } catch (IOException ex) {
                    return new WebResourceResponse("text/plain", "UTF-8", new ByteArrayInputStream(new byte[0]));
                }
            }
        });
        setContentView(view);
        view.loadUrl("https://panel.invalid/index.html?demo=1");
    }
}
