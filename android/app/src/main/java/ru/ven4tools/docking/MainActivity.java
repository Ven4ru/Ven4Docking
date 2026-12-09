package ru.ven4tools.docking;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.Intent;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.net.ConnectivityManager;
import android.net.Network;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowManager;
import android.view.inputmethod.InputMethodManager;
import android.webkit.JavascriptInterface;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;
import android.widget.Toast;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Ven4Docking launcher: a HOME activity that shows the PC panel full screen.
 * Not paired → pairing screen. Paired → WebView with the agent's panel; the page gets the token
 * through the DockAndroid bridge (never in the URL).
 * Provisioning from the PC over adb (editor wizard):
 *   adb shell am start -n ru.ven4tools.docking/.MainActivity --es url http://PC:8765/ --es token TOKEN
 * Escape hatch: 5 quick taps in the top-left corner.
 */
public class MainActivity extends Activity {
    private static final long RETRY_MS = 5000;
    private static final long REPORT_MS = 60000;
    private static final long UPDATE_CHECK_MS = 6 * 3600 * 1000L;
    /** The saved address has failed this long without a break → look for the PC on the LAN. */
    private static final long REDISCOVER_AFTER_MS = 30000;
    /** Repeat the LAN search at most this often while the PC stays away. */
    private static final long REDISCOVER_EVERY_MS = 60000;

    private final Handler ui = new Handler(Looper.getMainLooper());
    private final ExecutorService io = Executors.newCachedThreadPool();
    private Prefs prefs;
    /** Optional camera module (1.3): bound only while the camera is on. */
    private CameraLink camera;
    private FrameLayout root;
    private WebView web;
    private TextView status;
    /** Native "ПК не отвечает" screen: the reason and «Включить ПК» when the PC's MAC is known. */
    private LinearLayout statusBox;
    private TextView wakeButton;
    private TextView updatePlate;
    private PairingScreen pairing;
    /** 1.4: several PCs — the tongue, the list, the name plate; the two-finger swipe. */
    private PcSwitcher switcher;
    private TwoFingerSwipe swipe;
    private boolean failed;
    private int cornerTaps;
    private long firstTapAt;
    private ConnectivityManager.NetworkCallback netCb;
    /** Origin of the page currently shown; the bridge hands out the token only to the paired agent. */
    private volatile String pageOrigin = "";
    private volatile Updater.Latest latest;
    /** UI thread only: since when the saved address fails (0 = answering), a search is running, its generation. */
    private long offlineSince;
    private boolean searching;
    private int searchGen;

    private final Runnable retry = () -> { if (failed) load(); };
    private final Runnable rediscover = this::rediscover;
    /** A switched-off PC may leave the page load hanging for minutes on a blank screen: give up after 15 s. */
    private static final long LOAD_TIMEOUT_MS = 15000;
    private boolean loading;
    private final Runnable loadTimeout = () -> {
        if (!loading || web == null) return;
        loading = false;
        fail("ПК не отвечает");
        web.stopLoading(); // after fail(): onPageFinished then sees failed and does not count it as online
    };
    private final Runnable rehide = () -> { if (hasWindowFocus()) Screen.immersive(this); };
    private final Runnable report = new Runnable() {
        @Override public void run() { sendReport(); ui.postDelayed(this, REPORT_MS); }
    };
    private final Runnable updateCheck = new Runnable() {
        @Override public void run() { checkUpdate(false); ui.postDelayed(this, UPDATE_CHECK_MS); }
    };

    @Override
    @SuppressWarnings("deprecation")
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        prefs = new Prefs(this);
        camera = new CameraLink(this);
        Screen.keepOn(this);
        DeviceInfo.webView(this); // cache the WebView version on the UI thread
        if (BuildConfig.DEBUG) WebView.setWebContentsDebuggingEnabled(true);

        root = new FrameLayout(this);
        root.setBackgroundColor(PairingScreen.BG);
        status = new TextView(this);
        status.setTextColor(PairingScreen.MUTE);
        status.setTextSize(16);
        status.setGravity(Gravity.CENTER);
        status.setPadding(48, 48, 48, 48);
        wakeButton = new TextView(this);
        wakeButton.setText("Включить ПК");
        wakeButton.setTextSize(16);
        wakeButton.setTextColor(Color.rgb(11, 13, 18));
        wakeButton.setGravity(Gravity.CENTER);
        GradientDrawable wakeBg = new GradientDrawable();
        wakeBg.setColor(PairingScreen.ACC);
        wakeBg.setCornerRadius(dp(22));
        wakeButton.setBackground(wakeBg);
        wakeButton.setPadding(dp(26), dp(10), dp(26), dp(10));
        wakeButton.setVisibility(View.GONE);
        wakeButton.setOnClickListener(v -> wakePc());
        statusBox = new LinearLayout(this);
        statusBox.setOrientation(LinearLayout.VERTICAL);
        statusBox.setGravity(Gravity.CENTER);
        statusBox.setBackgroundColor(PairingScreen.BG);
        statusBox.addView(status, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        statusBox.addView(wakeButton, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        statusBox.setVisibility(View.GONE);
        // small pill at the bottom edge next to the page dots: sits in the gap below the blocks
        updatePlate = new TextView(this);
        updatePlate.setTextColor(Color.rgb(11, 13, 18));
        GradientDrawable pill = new GradientDrawable();
        pill.setColor(PairingScreen.ACC);
        pill.setCornerRadius(dp(10));
        updatePlate.setBackground(pill);
        updatePlate.setTextSize(10);
        updatePlate.setIncludeFontPadding(false);
        updatePlate.setPadding(dp(9), dp(2), dp(9), dp(2));
        updatePlate.setVisibility(View.GONE);
        updatePlate.setOnClickListener(v -> explainUpdate(latest));
        setContentView(root);
        // the navigation bar may come back (keyboard, dialogs, an edge swipe): hide it again
        getWindow().getDecorView().setOnSystemUiVisibilityChangeListener(vis -> {
            if ((vis & View.SYSTEM_UI_FLAG_HIDE_NAVIGATION) == 0) {
                ui.removeCallbacks(rehide);
                ui.postDelayed(rehide, 2500);
            }
        });

        switcher = new PcSwitcher(this, prefs, io, ui, new PcSwitcher.Listener() {
            @Override public void select(String id) { switchTo(id); }
            @Override public void add() { showPairing(null); }
            @Override public void forgotten(String id, boolean wasActive) {
                if (!wasActive) return;
                // the camera, the retries and the LAN search belonged to the forgotten PC (as in switchTo)
                stopPanel();
                if (prefs.paired()) { showPanel(); switcher.showName(prefs.activeName()); } else showPairing(null);
            }
        });
        // both fingers travel 15 % of the (landscape) width, at least 80 dp
        android.util.DisplayMetrics dm = getResources().getDisplayMetrics();
        swipe = new TwoFingerSwipe(Math.max(dp(80), Math.max(dm.widthPixels, dm.heightPixels) * 0.15f));

        takeProvisioning(getIntent());
        if (prefs.paired()) showPanel(); else showPairing(null);
        watchNetwork();
    }

    // ---------- screens ----------

    /**
     * Pairing. With another paired PC on the phone (adding a PC, a revoked PC) «Назад» returns to the panel
     * of a paired PC (spec «Несколько ПК», section 3).
     */
    private void showPairing(String notice) {
        stopPanel();
        switcher.detach();
        if (pairing == null) pairing = new PairingScreen(this, prefs, io, ui, () -> {
            showPanel();
            switcher.showName(prefs.activeName());
        });
        pairing.setBack(prefs.pairedCount() > 0 ? this::backFromPairing : null);
        root.removeAllViews();
        root.addView(pairing.view(), match());
        pairing.showChoose(notice);
    }

    private void backFromPairing() {
        if (!prefs.paired()) {
            for (PcList.Pc p : prefs.pcs()) if (p.paired()) { prefs.select(p.id); break; }
        }
        if (prefs.paired()) showPanel(); else showPairing(null);
    }

    /** 1.4: the panel of another PC (its address, its token). */
    private void switchTo(String id) {
        if (id == null || id.isEmpty()) return;
        if (!id.equals(prefs.activeId()) && !prefs.select(id)) return;
        // the camera, the retries and the LAN search belonged to the PC shown before
        stopPanel();
        if (prefs.paired()) showPanel(); else showPairing(null);
        switcher.showName(prefs.activeName());
    }

    private void showPanel() {
        if (pairing != null) pairing.stop();
        // the address field may have left the keyboard and the navigation bar on screen
        View focus = getCurrentFocus();
        InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
        if (focus != null && imm != null) imm.hideSoftInputFromWindow(focus.getWindowToken(), 0);
        Screen.immersive(this);
        root.removeAllViews();
        createWeb();
        root.addView(statusBox, match());
        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM | Gravity.END);
        // bottom-right corner: the page dots and the panel's «program is running» plate sit bottom-center
        lp.setMargins(0, 0, dp(10), dp(2));
        root.addView(updatePlate, lp);
        switcher.attach(root);
        load();
        ui.removeCallbacks(report);
        ui.postDelayed(report, 3000);
        ui.removeCallbacks(updateCheck);
        ui.postDelayed(updateCheck, 5000);
    }

    private void stopPanel() {
        camera.stop();
        ui.removeCallbacks(report);
        ui.removeCallbacks(updateCheck);
        ui.removeCallbacks(retry);
        markOnline();
        if (web != null) {
            root.removeView(web);
            web.destroy();
            web = null;
        }
        pageOrigin = "";
        failed = false;
    }

    private static FrameLayout.LayoutParams match() {
        return new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
    }

    private void createWeb() {
        if (web != null) {
            root.removeView(web);
            web.destroy();
        }
        web = new WebView(this);
        web.setBackgroundColor(PairingScreen.BG);
        WebSettings s = web.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setTextZoom(100);
        s.setCacheMode(WebSettings.LOAD_NO_CACHE);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        web.addJavascriptInterface(new Bridge(), "DockAndroid");
        web.setWebChromeClient(new WebChromeClient());
        web.setWebViewClient(new WebViewClient() {
            @Override
            public void onPageStarted(WebView v, String url, android.graphics.Bitmap icon) {
                pageOrigin = Prefs.origin(url);
            }

            @Override
            public void onPageFinished(WebView v, String url) {
                pageOrigin = Prefs.origin(url);
                loading = false;
                ui.removeCallbacks(loadTimeout);
                if (!failed) {
                    statusBox.setVisibility(View.GONE);
                    markOnline();
                }
            }

            @Override
            public void onReceivedError(WebView v, WebResourceRequest req, WebResourceError err) {
                if (req.isForMainFrame()) fail("ПК не отвечает (" + err.getDescription() + ")");
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest req) {
                // the panel never navigates away from the agent
                return !Prefs.origin(req.getUrl().toString()).equals(Prefs.origin(prefs.baseUrl()));
            }

            @Override
            public boolean onRenderProcessGone(WebView v, RenderProcessGoneDetail d) {
                // Android 8+: renderer crashed or was killed for memory — rebuild instead of dying
                ui.post(() -> { if (prefs.paired()) { createWeb(); load(); } });
                return true;
            }
        });
        root.addView(web, 0, match());
    }

    private void load() {
        ui.removeCallbacks(retry);
        if (web == null) return;
        failed = false;
        // until the page finishes the saved address counts as silent: a switched-off PC may leave the
        // connection hanging for minutes instead of failing, and the 30 s countdown must run meanwhile
        markOffline();
        loading = true;
        ui.removeCallbacks(loadTimeout);
        ui.postDelayed(loadTimeout, LOAD_TIMEOUT_MS);
        web.loadUrl(prefs.baseUrl());
    }

    private void fail(String why) {
        failed = true;
        loading = false;
        ui.removeCallbacks(loadTimeout);
        status.setText(why + "\n\nПовтор каждые 5 секунд…");
        wakeButton.setVisibility(prefs.canWake() ? View.VISIBLE : View.GONE);
        statusBox.setVisibility(View.VISIBLE);
        ui.removeCallbacks(retry);
        ui.postDelayed(retry, RETRY_MS);
        markOffline();
    }

    // ---------- wake on LAN ----------

    /** Magic packet to the PC (MAC and broadcast address remembered from the panel's layout). */
    private boolean wakePc() {
        final String mac = prefs.wakeMac(), broadcast = prefs.wakeBroadcast();
        if (WakeOnLan.parseMac(mac) == null) return false;
        io.execute(() -> {
            final int sent = WakeOnLan.wake(mac, broadcast);
            ui.post(() -> Toast.makeText(this, sent > 0 ? "Сигнал включения отправлен" : "Не удалось отправить сигнал включения",
                    Toast.LENGTH_SHORT).show());
        });
        return true;
    }

    // ---------- re-finding the PC after its address changed ----------

    /** The saved address is not answering (page still loading or failed, or the panel lost the agent). */
    private void markOffline() {
        if (offlineSince != 0) return;
        offlineSince = System.currentTimeMillis();
        ui.removeCallbacks(rediscover);
        ui.postDelayed(rediscover, REDISCOVER_AFTER_MS);
    }

    private void markOnline() {
        offlineSince = 0;
        searchGen++;
        ui.removeCallbacks(rediscover);
    }

    /**
     * UDP scan + proof (see {@link Rediscovery}) off the UI thread. The normal 5 s retries go on meanwhile;
     * if nothing proves itself (or broadcasts don't pass on this network), nothing changes.
     */
    private void rediscover() {
        if (offlineSince == 0 || searching || web == null || !prefs.paired()) return;
        searching = true;
        final int gen = searchGen;
        // 1.4: only the selected PC is searched for; the others when the person switches to them
        final String base = prefs.baseUrl(), token = prefs.token(), pcId = prefs.activeId();
        io.execute(() -> {
            String found = null;
            try { found = Rediscovery.find(base, token); } catch (RuntimeException ignored) { }
            final String moved = found;
            ui.post(() -> {
                searching = false;
                if (gen != searchGen || offlineSince == 0 || web == null) return; // back online or screen changed
                if (moved != null && pcId.equals(prefs.activeId()) && token.equals(prefs.token())
                        && prefs.moveTo(pcId, base, moved)) {
                    markOnline(); // a fresh 30 s window if the new address fails too
                    Toast.makeText(this, "Компьютер найден по новому адресу", Toast.LENGTH_SHORT).show();
                    showPanel();
                    return;
                }
                ui.removeCallbacks(rediscover);
                ui.postDelayed(rediscover, REDISCOVER_EVERY_MS);
            });
        });
    }

    // ---------- provisioning, report, update ----------

    /** url/token extras from the editor's adb wizard. */
    private void takeProvisioning(Intent i) {
        if (i == null) return;
        String base = Prefs.normalizeBase(i.getStringExtra("url"), BuildConfig.AGENT_PORT);
        String token = i.getStringExtra("token");
        // 1.4: a PC with this address is updated, a new one is added; other PCs stay as they are
        if (base != null && token != null && !token.trim().isEmpty()) {
            if (!prefs.savePairing(base, token.trim())) {
                Toast.makeText(this, "Привязано уже " + PcList.MAX + " ПК — забудьте один в списке компьютеров", Toast.LENGTH_LONG).show();
            }
        } else if (base != null) prefs.provisionAddress(base);
        // don't keep the token in the launch intent
        i.removeExtra("token");
    }

    private void sendReport() {
        final String base = prefs.baseUrl(), token = prefs.token(), pcId = prefs.activeId();
        if (base.isEmpty() || token.isEmpty()) return;
        io.execute(() -> {
            try {
                Http.Response r = Http.postJson(base + "api/v1/phone", token, DeviceInfo.report(this).toString());
                if (r.code == 401) ui.post(() -> {
                    // the PC this report went to revoked the phone; the person may have switched to another PC since
                    if (!prefs.forgetToken(pcId, token) || !pcId.equals(prefs.activeId())) return;
                    showPairing("Компьютер отозвал привязку этого телефона. Привяжите заново.");
                });
            } catch (Exception ignored) {
                // PC away: the page shows "ПК не отвечает"
            }
        });
    }

    private void checkUpdate(final boolean verbose) {
        final String base = prefs.baseUrl(), token = prefs.token();
        if (base.isEmpty()) return;
        io.execute(() -> {
            Updater.Latest l = null;
            try { l = Updater.check(base, token); } catch (Exception ignored) { }
            final Updater.Latest found = l;
            ui.post(() -> {
                latest = found;
                if (found != null) {
                    updatePlate.setText("Есть версия " + found.version + " · обновите на ПК");
                    updatePlate.setVisibility(View.VISIBLE);
                } else {
                    updatePlate.setVisibility(View.GONE);
                    if (verbose) Toast.makeText(this, "Установлена последняя версия " + BuildConfig.VERSION_NAME, Toast.LENGTH_SHORT).show();
                }
            });
        });
    }

    /** The launcher never installs itself: the editor on the PC updates it over adb. */
    private void explainUpdate(final Updater.Latest l) {
        if (l == null) return;
        Toast.makeText(this, "Откройте Ven4Docking на ПК → «Телефоны» → «Обновить лаунчер» (телефон — по кабелю или через отладку по Wi-Fi)",
                Toast.LENGTH_LONG).show();
    }

    private void watchNetwork() {
        ConnectivityManager cm = (ConnectivityManager) getSystemService(Context.CONNECTIVITY_SERVICE);
        if (cm == null) return;
        netCb = new ConnectivityManager.NetworkCallback() {
            @Override public void onAvailable(Network n) { ui.postDelayed(() -> { if (failed) load(); }, 1500); }
        };
        try { cm.registerDefaultNetworkCallback(netCb); } catch (RuntimeException ignored) { }
    }

    // ---------- activity plumbing ----------

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        String before = prefs.baseUrl() + "|" + prefs.token();
        takeProvisioning(intent);
        if (!before.equals(prefs.baseUrl() + "|" + prefs.token())) {
            // the editor picked another PC (or paired this one again): nothing of the page shown before may go on
            stopPanel();
            if (prefs.paired()) showPanel(); else showPairing(null);
            switcher.showName(prefs.activeName());
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        Screen.immersive(this);
        if (web != null) web.onResume();
        camera.onResume();
    }

    /** Left the screen or the screen went off: the camera must not keep filming (spec 1.3, section 2). */
    @Override
    protected void onPause() {
        camera.onPause();
        super.onPause();
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) Screen.immersive(this);
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent e) {
        if (e.getActionMasked() == MotionEvent.ACTION_DOWN) {
            float corner = 72 * getResources().getDisplayMetrics().density;
            if (e.getX() < corner && e.getY() < corner) {
                long now = System.currentTimeMillis();
                if (now - firstTapAt > 3000) { firstTapAt = now; cornerTaps = 0; }
                if (++cornerTaps >= 5) { cornerTaps = 0; menu(); return true; }
            }
        }
        if (twoFingers(e)) return true;
        return super.dispatchTouchEvent(e);
    }

    /**
     * 1.4: two fingers left / right over the panel — the next / previous PC (2+ PCs only). Once the gesture is
     * recognised the page gets a cancel and nothing more of it.
     */
    private boolean twoFingers(MotionEvent e) {
        int action = e.getActionMasked();
        if (web == null || prefs.pcCount() < 2 || switcher.isOpen()) { swipe.endIfUp(action); return false; }
        boolean was = swipe.consumed();
        int n = Math.min(2, e.getPointerCount());
        float[] xs = new float[2], ys = new float[2];
        for (int i = 0; i < n; i++) { xs[i] = e.getX(i); ys[i] = e.getY(i); }
        int dir = swipe.feed(action, e.getPointerCount(), xs, ys);
        swipe.endIfUp(action);
        if (dir != 0) {
            MotionEvent cancel = MotionEvent.obtain(e);
            cancel.setAction(MotionEvent.ACTION_CANCEL);
            super.dispatchTouchEvent(cancel);
            cancel.recycle();
            switchTo(prefs.neighbour(dir));
            return true;
        }
        return was;
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        // home screen: Back does nothing, except closing the PC list or leaving «Добавить ПК»
        if (switcher.isOpen()) switcher.close();
        else if (web == null && pairing != null) pairing.goBack();
    }

    private void menu() {
        final java.util.List<String> names = new java.util.ArrayList<>();
        final java.util.List<Runnable> acts = new java.util.ArrayList<>();
        names.add("Привязать заново");
        acts.add(() -> { prefs.forgetToken(); showPairing(null); });
        // 1.4: one more PC; the list (also reachable from the tongue with 2+ PCs)
        if (prefs.paired()) {
            names.add("Добавить ПК");
            acts.add(() -> {
                if (prefs.full()) Toast.makeText(this, "Можно привязать до " + PcList.MAX + " ПК", Toast.LENGTH_SHORT).show();
                else showPairing(null);
            });
        }
        if (web != null) {
            names.add("Компьютеры…");
            acts.add(switcher::open);
        }
        names.add("Перезагрузить панель");
        acts.add(() -> { if (prefs.paired()) showPanel(); });
        names.add("Проверить обновление");
        acts.add(() -> checkUpdate(true));
        names.add("О лаунчере");
        acts.add(this::about);
        names.add("Настройки Android");
        acts.add(() -> startActivity(new Intent(Settings.ACTION_SETTINGS)));
        names.add("Выбрать рабочий стол");
        acts.add(() -> startActivity(new Intent(Settings.ACTION_HOME_SETTINGS)));
        names.add("Отмена");
        acts.add(() -> { });
        new AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog_Alert)
                .setTitle("Ven4Docking")
                .setItems(names.toArray(new String[0]), (d, which) -> acts.get(which).run())
                .show().setOnDismissListener(d -> Screen.immersive(this));
    }

    private int dp(int v) { return Math.round(v * getResources().getDisplayMetrics().density); }

    private void about() {
        String msg = "Лаунчер " + BuildConfig.VERSION_NAME + " (" + BuildConfig.VERSION_CODE + ")"
                + "\nAndroid " + Build.VERSION.RELEASE + " (API " + Build.VERSION.SDK_INT + "), " + Build.MODEL
                + "\nWebView " + DeviceInfo.webView(this)
                + "\nПК: " + (prefs.baseUrl().isEmpty() ? "не задан" : prefs.activeName() + " · " + prefs.baseUrl())
                + (prefs.paired() ? " (привязан)" : " (не привязан)")
                + "\nКомпьютеров на телефоне: " + prefs.pcCount() + " из " + PcList.MAX;
        new AlertDialog.Builder(this, android.R.style.Theme_DeviceDefault_Dialog_Alert)
                .setTitle("О лаунчере").setMessage(msg).setPositiveButton("OK", null).show()
                .setOnDismissListener(d -> Screen.immersive(this));
    }

    @Override
    protected void onDestroy() {
        camera.stop();
        ui.removeCallbacksAndMessages(null);
        if (pairing != null) pairing.stop();
        ConnectivityManager cm = (ConnectivityManager) getSystemService(Context.CONNECTIVITY_SERVICE);
        if (cm != null && netCb != null) {
            try { cm.unregisterNetworkCallback(netCb); } catch (RuntimeException ignored) { }
        }
        if (web != null) web.destroy();
        io.shutdownNow();
        super.onDestroy();
    }

    /** The page shown is the paired agent's: only it may use the token, the wake and the camera. */
    private boolean fromAgent() {
        String base = prefs.baseUrl();
        return !base.isEmpty() && pageOrigin.equals(Prefs.origin(base));
    }

    /** Exposed to the panel page as window.DockAndroid (contract «Мост телефона»). */
    private class Bridge {
        /** 0.0–1.0, or negative to follow the system setting. */
        @JavascriptInterface
        public void setBrightness(final float level) {
            ui.post(() -> {
                WindowManager.LayoutParams lp = getWindow().getAttributes();
                lp.screenBrightness = level < 0 ? WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE
                        : Math.max(0.01f, Math.min(1f, level));
                getWindow().setAttributes(lp);
            });
        }

        @JavascriptInterface
        public String version() { return BuildConfig.VERSION_NAME; }

        /**
         * 1.4: the agent's host name (state.host) — becomes the PC's name in the list unless the person renamed it.
         * Only the selected PC's page is listened to.
         */
        @JavascriptInterface
        public void hostName(final String host) {
            if (!fromAgent()) return;
            ui.post(() -> { if (fromAgent()) { prefs.hostName(host); switcher.refresh(); } });
        }

        /**
         * The panel lost / found the agent ("ПК не отвечает" on / off; extension of the bridge contract).
         * Starts the 30 s countdown to the LAN search. Only the paired agent's page is listened to.
         */
        @JavascriptInterface
        public void offline(final boolean off) {
            String base = prefs.baseUrl();
            if (base.isEmpty() || !pageOrigin.equals(Prefs.origin(base))) return;
            ui.post(() -> { if (web == null) return; if (off) markOffline(); else markOnline(); });
        }

        /** PC's MAC and broadcast address from layout.wol, remembered for «Включить ПК» (paired agent only). */
        @JavascriptInterface
        public void setWake(final String mac, final String broadcast) {
            if (!fromAgent()) return;
            // the PC list lives on the UI thread; a switch to another PC may happen between this call and the write,
            // so the page is checked again there (as hostName does)
            ui.post(() -> { if (fromAgent()) prefs.saveWake(mac, broadcast); });
        }

        /** Is the PC's MAC known (the panel shows «Включить ПК» on "ПК не отвечает")? */
        @JavascriptInterface
        public boolean canWake() { return prefs.canWake(); }

        /** Sends the magic packet; false when the MAC is unknown. */
        @JavascriptInterface
        public boolean wake() {
            String base = prefs.baseUrl();
            if (base.isEmpty() || !pageOrigin.equals(Prefs.origin(base))) return false;
            return wakePc();
        }

        /** {"level","temp","charging"} */
        @JavascriptInterface
        public String battery() { return DeviceInfo.battery(MainActivity.this).toString(); }

        /** {"model","android","webview","deviceId"} */
        @JavascriptInterface
        public String info() { return DeviceInfo.info(MainActivity.this, prefs.deviceId()).toString(); }

        // ---------- camera module (1.3, contract «Мост лаунчера для панели») ----------

        /** {"installed","version","permission","cameras":[{"id","facing"}]}; "" for a foreign page. */
        @JavascriptInterface
        public String cameraModule() { return fromAgent() ? camera.moduleJson() : ""; }

        /**
         * {"start","quality","camera"} from POST /api/v1/camera/start (after the person agreed on the panel).
         * The launcher adds the agent's address and the token itself. false: not started.
         */
        @JavascriptInterface
        public boolean cameraStart(final String json) {
            if (!fromAgent()) return false;
            final CameraBridge.Start s = CameraBridge.parseStart(json);
            if (s == null || !camera.installed() || camera.isRunning()) return false;
            final String base = prefs.baseUrl(), token = prefs.token();
            if (CameraBridge.wsUrl(base) == null || token.isEmpty()) return false;
            ui.post(() -> camera.start(s, base, token));
            return true;
        }

        @JavascriptInterface
        public void cameraStop() {
            if (!fromAgent()) return;
            ui.post(camera::stop);
        }

        /** {"state":"off"|"starting"|"on"|"error","error"?,"fps"?}; "" for a foreign page. */
        @JavascriptInterface
        public String cameraState() { return fromAgent() ? camera.stateJson() : ""; }

        /**
         * Bearer token for the page's API calls (extension of the bridge contract). Answered only
         * while the WebView shows the paired agent, so another origin can never read it.
         */
        @JavascriptInterface
        public String token() {
            String base = prefs.baseUrl();
            if (base.isEmpty() || !pageOrigin.equals(Prefs.origin(base))) return "";
            return prefs.token();
        }
    }
}
