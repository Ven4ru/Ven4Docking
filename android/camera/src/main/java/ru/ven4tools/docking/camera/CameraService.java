package ru.ven4tools.docking.camera;

import android.Manifest;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageManager;
import android.content.pm.ServiceInfo;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.Message;
import android.os.Messenger;
import android.os.PowerManager;
import android.os.Process;
import android.os.RemoteException;
import android.os.SystemClock;

import java.io.IOException;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.TimeUnit;

/**
 * The camera of the phone for the PC. Bound by the Ven4Docking launcher only (signature permission,
 * and the sender's signature is checked again on every message). Works only between MSG_START and
 * MSG_STOP: a foreground service of type camera with the «Идёт съёмка для ПК» notification.
 * Stops on MSG_STOP, on the unbind of the launcher and on every rule of {@link StopRules}.
 * Messenger contract (spec 1.3, section 11): MSG_START (Bundle: url, token, start, quality, camera),
 * MSG_STOP, answers MSG_STATE (Bundle: state, error, fps).
 */
public class CameraService extends Service {
    static final int MSG_START = 1, MSG_STOP = 2, MSG_STATE = 3;
    private static final int NOTE_ID = 1;
    private static final String CHANNEL = "camera";
    private static final int CONNECT_TIMEOUT_MS = 10_000;
    private static final long PING_MS = 3000;
    /** Frames waiting for the network; when full, frames are dropped until the next key frame. */
    private static final int QUEUE = 45;

    private final Handler main = new Handler(Looper.getMainLooper());
    private Messenger messenger;
    private Messenger client;

    // main thread only
    private String state = "off";
    private String error;
    private int fps;
    private int session;          // increments on every start / stop: late callbacks of an old session are ignored
    private long startedAt;
    private Pipeline pipeline;
    private BroadcastReceiver screenOff;
    private boolean screenGone;

    private volatile WsClient ws;
    private volatile Thread sender;
    private final BlockingQueue<byte[]> queue = new ArrayBlockingQueue<>(QUEUE);
    private volatile boolean waitKey;

    @Override
    public void onCreate() {
        super.onCreate();
        messenger = new Messenger(new Handler(Looper.getMainLooper(), this::onMessage));
    }

    @Override
    public IBinder onBind(Intent intent) { return messenger.getBinder(); }

    /** The launcher let go (left the screen, died, or unbound): the camera stops. */
    @Override
    public boolean onUnbind(Intent intent) {
        stopCamera("off", null);
        client = null;
        return false;
    }

    @Override
    public void onDestroy() {
        stopCamera("off", null);
        super.onDestroy();
        // spec 1.3: without a running camera there is no module process (Android would keep it cached)
        main.postDelayed(() -> Process.killProcess(Process.myPid()), 500);
    }

    private boolean onMessage(Message m) {
        // the manifest permission already limits binding; the sender must also carry our signature
        if (getPackageManager().checkSignatures(m.sendingUid, Process.myUid()) != PackageManager.SIGNATURE_MATCH) return true;
        switch (m.what) {
            case MSG_START:
                if (m.replyTo != null) client = m.replyTo;
                Bundle b = m.getData();
                start(b.getString("url"), b.getString("token"), b.getString("start"), b.getString("quality"), b.getString("camera"));
                return true;
            case MSG_STOP:
                stopCamera("off", null);
                return true;
            default:
                return false;
        }
    }

    // ---------- start ----------

    private void start(final String url, final String token, final String start, final String quality, final String camera) {
        if (!"off".equals(state) && !"error".equals(state)) return; // already on: one camera at a time
        if (url == null || token == null || start == null || start.isEmpty()) { fail("неполная команда"); return; }
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            fail("нет разрешения на камеру");
            return;
        }
        final int my = ++session;
        startedAt = SystemClock.elapsedRealtime();
        screenGone = false;
        error = null;
        fps = 0;
        try {
            foreground();
        } catch (RuntimeException e) {
            fail("Android не дал включить камеру");
            return;
        }
        watchScreen();
        setState("starting", null);
        new Thread(() -> open(my, url, token, start, quality, camera), "cam-start").start();
        main.postDelayed(watchdog, 1000);
    }

    /** Off the main thread: plan, connect, hello, camera. */
    private void open(int my, String url, String token, String start, String quality, String camera) {
        Pipeline.Plan plan;
        try {
            plan = Pipeline.plan(this, camera, quality);
        } catch (Exception e) {
            plan = null;
        }
        if (plan == null || plan.mode == null) {
            main.post(() -> { if (my == session) stopCamera("error", "камера не поддерживается"); });
            return;
        }
        WsClient c;
        try {
            c = WsClient.connect(url, token, CONNECT_TIMEOUT_MS, new WsClient.Listener() {
                @Override public void onText(String text) { main.post(() -> { if (my == session) order(text); }); }

                @Override public void onClosed(String why) {
                    main.post(() -> { if (my == session && !"off".equals(state)) stopCamera("off", why); });
                }
            });
            c.sendText(Protocol.hello(start, plan.mode, plan.cameraId, plan.rotation));
        } catch (WsClient.Refused e) {
            final String why = refusal(e.code);
            main.post(() -> { if (my == session) stopCamera("error", why); });
            return;
        } catch (IOException e) {
            main.post(() -> { if (my == session) stopCamera("error", StopRules.NO_LINK); });
            return;
        }
        final WsClient conn = c;
        final Pipeline.Plan p = plan;
        main.post(() -> {
            if (my != session) { new Thread(conn::close, "ws-close").start(); return; }
            ws = conn;
            queue.clear();
            waitKey = false;
            Thread t = new Thread(() -> send(conn), "cam-send");
            sender = t;
            t.start();
            pipeline = new Pipeline(this, new Pipeline.Sink() {
                @Override public void onFrame(boolean key, long ptsUs, byte[] packet) { offer(key, packet); }

                @Override public void onError(String why) {
                    main.post(() -> { if (my == session) stopCamera("error", why); });
                }
            });
            try {
                pipeline.start(p);
                setState("on", null);
            } catch (Exception e) {
                stopCamera("error", "камера не открылась");
            }
        });
    }

    static String refusal(int code) {
        switch (code) {
            case 401: return "ПК не принял токен телефона";
            case 403: return "камера не разрешена для этого телефона";
            case 409: return "на ПК уже работает другая камера";
            case 404: return "на ПК не установлен модуль камеры";
            default: return "ПК отказал (" + code + ")";
        }
    }

    // ---------- frames → network ----------

    /** Encoder thread: a full queue (slow network) drops frames until the next key frame. */
    private void offer(boolean key, byte[] packet) {
        if (packet.length > Protocol.MAX_FRAME) { waitKey = true; Pipeline p = pipeline; if (p != null) p.requestKey(); return; }
        if (waitKey && !key) return;
        if (queue.offer(packet)) { if (key) waitKey = false; return; }
        queue.clear();
        waitKey = true;
        if (key && queue.offer(packet)) waitKey = false;
        Pipeline p = pipeline;
        if (p != null && waitKey) p.requestKey();
    }

    private void send(WsClient c) {
        long lastPing = SystemClock.elapsedRealtime();
        try {
            while (!c.isClosed()) {
                byte[] b = queue.poll(500, TimeUnit.MILLISECONDS);
                if (b != null) c.sendBinary(b);
                long now = SystemClock.elapsedRealtime();
                if (now - lastPing >= PING_MS) { c.ping(); lastPing = now; }
            }
        } catch (IOException | InterruptedException ignored) {
            // the reader reports the broken link; the watchdog stops after 10 s of silence anyway
        }
    }

    /** Orders of the agent: key, stop, rate. */
    private void order(String text) {
        Protocol.Op op = Protocol.parseOp(text);
        if (op == null) return;
        if ("key".equals(op.op)) { if (pipeline != null) pipeline.requestKey(); }
        else if ("rate".equals(op.op)) { if (pipeline != null) pipeline.setRate(op.kbps); }
        else if ("stop".equals(op.op)) stopCamera("off", op.reason == null || op.reason.isEmpty() ? "выключено на ПК" : op.reason);
    }

    // ---------- rules ----------

    private final Runnable watchdog = new Runnable() {
        @Override
        public void run() {
            if (!"starting".equals(state) && !"on".equals(state)) return;
            long now = SystemClock.elapsedRealtime();
            WsClient c = ws;
            // before the connection is up the link counts from the start (10 s to connect)
            long link = c != null ? toElapsed(c.lastInbound()) : startedAt;
            Intent bat = registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
            float temp = Float.NaN;
            int pct = -1;
            boolean charging = false;
            if (bat != null) {
                int t = bat.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, Integer.MIN_VALUE);
                if (t != Integer.MIN_VALUE) temp = t / 10f;
                int level = bat.getIntExtra(BatteryManager.EXTRA_LEVEL, -1), scale = bat.getIntExtra(BatteryManager.EXTRA_SCALE, 100);
                if (level >= 0 && scale > 0) pct = level * 100 / scale;
                charging = bat.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0;
            }
            PowerManager pm = (PowerManager) getSystemService(Context.POWER_SERVICE);
            boolean screenOn = !screenGone && (pm == null || pm.isInteractive());
            String why = StopRules.check(now, startedAt, link, temp, pct, charging, screenOn);
            if (why != null) { stopCamera("off", why); return; }
            if ("on".equals(state) && pipeline != null) {
                int n = pipeline.takeFrames();
                if (n != fps) { fps = n; report(); }
            }
            main.postDelayed(this, 1000);
        }
    };

    /** WsClient keeps nanoTime-based ms; the rules work in elapsedRealtime: convert by the current offset. */
    private static long toElapsed(long monoMs) {
        return SystemClock.elapsedRealtime() - (System.nanoTime() / 1_000_000 - monoMs);
    }

    private void watchScreen() {
        if (screenOff != null) return;
        screenOff = new BroadcastReceiver() {
            @Override public void onReceive(Context c, Intent i) { screenGone = true; stopCamera("off", StopRules.SCREEN_OFF); }
        };
        registerReceiver(screenOff, new IntentFilter(Intent.ACTION_SCREEN_OFF));
    }

    // ---------- stop ----------

    private void fail(String why) {
        setState("error", why);
    }

    /** Stops everything this session started; state "off" (with the reason, if any) or "error". */
    private void stopCamera(String newState, String why) {
        boolean wasRunning = "starting".equals(state) || "on".equals(state);
        session++;
        main.removeCallbacks(watchdog);
        Pipeline p = pipeline;
        pipeline = null;
        if (p != null) p.stop();
        WsClient c = ws;
        ws = null;
        // the close frame is network I/O: never on the main thread
        if (c != null) new Thread(c::close, "ws-close").start();
        Thread t = sender;
        sender = null;
        if (t != null) t.interrupt();
        queue.clear();
        if (screenOff != null) {
            try { unregisterReceiver(screenOff); } catch (IllegalArgumentException ignored) { }
            screenOff = null;
        }
        if (wasRunning || "error".equals(newState)) {
            stopForegroundCompat();
            fps = 0;
            setState(newState, why);
        }
    }

    @SuppressWarnings("deprecation")
    private void stopForegroundCompat() {
        if (Build.VERSION.SDK_INT >= 24) stopForeground(STOP_FOREGROUND_REMOVE); else stopForeground(true);
    }

    // ---------- notification and state ----------

    @SuppressWarnings("deprecation")
    private void foreground() {
        NotificationManager nm = (NotificationManager) getSystemService(Context.NOTIFICATION_SERVICE);
        Notification.Builder b;
        if (Build.VERSION.SDK_INT >= 26) {
            if (nm != null && nm.getNotificationChannel(CHANNEL) == null) {
                NotificationChannel ch = new NotificationChannel(CHANNEL, "Камера для ПК", NotificationManager.IMPORTANCE_LOW);
                ch.setShowBadge(false);
                nm.createNotificationChannel(ch);
            }
            b = new Notification.Builder(this, CHANNEL);
        } else {
            b = new Notification.Builder(this).setPriority(Notification.PRIORITY_LOW);
        }
        Notification n = b.setSmallIcon(R.drawable.ic_cam)
                .setContentTitle("Идёт съёмка для ПК")
                .setContentText("Ven4Docking: камера телефона передаётся на компьютер")
                .setOngoing(true)
                .setShowWhen(true)
                .setWhen(System.currentTimeMillis())
                .setUsesChronometer(true)
                .setCategory(Notification.CATEGORY_SERVICE)
                .build();
        if (Build.VERSION.SDK_INT >= 29) startForeground(NOTE_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_CAMERA);
        else startForeground(NOTE_ID, n);
    }

    private void setState(String s, String why) {
        state = s;
        error = why;
        report();
    }

    private void report() {
        Messenger c = client;
        if (c == null) return;
        Message m = Message.obtain(null, MSG_STATE);
        Bundle b = new Bundle();
        b.putString("state", state);
        if (error != null) b.putString("error", error);
        b.putInt("fps", fps);
        m.setData(b);
        try { c.send(m); } catch (RemoteException e) { client = null; }
    }
}
