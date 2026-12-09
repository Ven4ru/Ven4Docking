package ru.ven4tools.docking;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Color;
import android.graphics.drawable.GradientDrawable;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaCodecList;
import android.media.MediaFormat;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.DisplayCutout;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.TextView;

import java.io.BufferedInputStream;
import java.io.BufferedReader;
import java.io.DataInputStream;
import java.io.IOException;
import java.io.InputStreamReader;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.LinkedBlockingQueue;

/**
 * 1.4 «Монитор»: the phone as the PC's second screen with touches, over USB (spec «Монитор», sections 6–7).
 * The agent starts it over adb (`am start -n ru.ven4tools.docking/.MonitorActivity --es key <session key>`) and
 * connects through `adb forward` to 127.0.0.1:27183 (video) and 127.0.0.1:27184 (control); both connections prove
 * the key ({@link MonitorProto}), other apps on the phone get nothing. Landscape, full screen, the screen stays on.
 * SurfaceView + hardware MediaCodec with low-latency keys; the decoder's output is drained by its own thread (otherwise
 * a ready frame waits for the next input — proven in the 08.12 test). The picture is drawn 1:1 in the area without the
 * camera cut-out. «← Панель», `bye`, a broken channel, no PC in 3 s, the screen off or leaving the screen —
 * back to the panel of the selected PC.
 */
public class MonitorActivity extends Activity implements SurfaceHolder.Callback {
    static final String TAG = "Ven4Monitor";
    private static final long DIM_AFTER_MS = 3000;
    private static final long DEBUG_HOLD_MS = 3000;
    private static final float DIM_ALPHA = 0.12f;
    private static final long AREA_SETTLE_MS = 300;

    private final Handler ui = new Handler(Looper.getMainLooper());
    private FrameLayout root;
    private SurfaceView view;
    private View pad;
    private TextView back, debugLine, lockedText;

    private volatile boolean running = true;
    private volatile boolean closing;
    private volatile Surface surface;
    private volatile ServerSocket videoServer, controlServer;
    private volatile Socket videoSock;
    /** The proven control connection (touches go here) and the newest one still to prove itself with `auth`. */
    private volatile Ctl ctl, pending;
    /** This session's key from `am start` (spec «Монитор» 10); null — started by an agent of 1.4.0. */
    private volatile MonitorProto.Key key;
    /** A connection has this long from `accept` to `auth` (the agent sends it right after `hello`). */
    private static final int AUTH_MS = 10000;
    /** How long closing waits for `exit` to go to the PC. */
    private static final long EXIT_WAIT_MS = 500;
    private final LinkedBlockingQueue<String> out = new LinkedBlockingQueue<>();

    /** UI thread: the area without the cut-out (null until laid out) and the picture inside it. */
    private MonitorArea.Rect area, pic;
    private volatile MonitorArea.Rect picRect;
    private volatile int videoW, videoH;
    private volatile boolean locked, debug;

    private volatile long listenAt, connectedAt, helloAt, headerAt;

    // statistics for the debug line
    private volatile int frames, bytesIn;
    private volatile long decSumUs, decN, lastTouchAt, touchLatency = -1;
    private volatile String codecName = "-";
    private final ConcurrentHashMap<Long, Long> queuedAt = new ConcurrentHashMap<>();

    /**
     * One control connection. A new connection from the PC replaces the old one (it may be half-dead) — but only once
     * it showed this session's key, so another app on the phone can neither read touches nor push the PC out.
     */
    private static final class Ctl {
        final Socket s;
        volatile boolean hello, authed;
        Ctl(Socket s) { this.s = s; }

        synchronized void write(String line) throws IOException {
            OutputStream os = s.getOutputStream();
            os.write(line.getBytes(StandardCharsets.US_ASCII));
            os.flush();
        }
    }

    private final Runnable dim = () -> { if (back != null) back.animate().alpha(DIM_ALPHA).setDuration(400).start(); };
    private final Runnable watchdog = new Runnable() {
        @Override public void run() {
            String why = MonitorRules.check(System.currentTimeMillis(), listenAt, connectedAt, helloAt, headerAt);
            if (why != null) { close(why, false); return; }
            if (running) ui.postDelayed(this, 250);
        }
    };
    private final Runnable sendHello = this::sendHello;
    private final Runnable stats = new Runnable() {
        @Override public void run() { showStats(); if (running) ui.postDelayed(this, 1000); }
    };

    @Override
    @SuppressWarnings("deprecation")
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        Screen.keepOn(this);
        if (Build.VERSION.SDK_INT >= 28) {
            // the window stays out of the cut-out; its insets are still checked below
            WindowManager.LayoutParams lp = getWindow().getAttributes();
            lp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_DEFAULT;
            getWindow().setAttributes(lp);
        }
        root = new FrameLayout(this);
        root.setBackgroundColor(Color.BLACK);
        view = new SurfaceView(this);
        view.getHolder().addCallback(this);
        root.addView(view, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        // touches: a transparent pad over the picture, under the button (pointer splitting keeps them apart)
        pad = new View(this);
        pad.setOnTouchListener((v, e) -> { touch(e); return true; });
        root.addView(pad, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

        lockedText = new TextView(this);
        lockedText.setText("ПК заблокирован");
        lockedText.setTextColor(Color.WHITE);
        lockedText.setTextSize(20);
        lockedText.setGravity(Gravity.CENTER);
        lockedText.setBackgroundColor(0xCC000000);
        lockedText.setVisibility(View.GONE);
        root.addView(lockedText, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));

        debugLine = new TextView(this);
        debugLine.setTextColor(0xFF7CFC00);
        debugLine.setTextSize(11);
        debugLine.setBackgroundColor(0x88000000);
        debugLine.setPadding(dp(6), dp(2), dp(6), dp(2));
        debugLine.setVisibility(View.GONE);
        root.addView(debugLine, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM | Gravity.START));

        back = new TextView(this);
        back.setText("← Панель");
        back.setTextColor(Color.WHITE);
        back.setTextSize(14);
        back.setGravity(Gravity.CENTER);
        back.setPadding(dp(12), 0, dp(12), 0);
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(0x66000000);
        bg.setStroke(dp(1), 0x55FFFFFF);
        bg.setCornerRadius(dp(20));
        back.setBackground(bg);
        back.setOnTouchListener(backTouch());
        root.addView(back, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, dp(40), Gravity.TOP | Gravity.START));

        root.setOnApplyWindowInsetsListener((v, insets) -> { layoutArea(insets); return insets; });
        root.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> {
            if (r - l != or - ol || b - t != ob - ot) layoutArea(root.getRootWindowInsets());
        });
        setContentView(root);
        Screen.immersive(this);
        getWindow().getDecorView().setOnSystemUiVisibilityChangeListener(vis -> Screen.immersive(this));

        key = MonitorProto.key(getIntent() == null ? null : getIntent().getStringExtra("key"));
        if (key == null) {
            // an agent of 1.4.0 (or another app) started the screen without a key: nothing listens, back to the panel
            Log.w(TAG, "started without a key");
            lockedText.setText("Обновите Ven4Docking на ПК до 1.4.1 или новее — без этого монитор не включится");
            lockedText.setVisibility(View.VISIBLE);
            ui.postDelayed(() -> close("no_key", false), 5000);
            return;
        }
        listenAt = System.currentTimeMillis();
        start(new Thread(this::controlLoop, "mon-control"));
        start(new Thread(this::senderLoop, "mon-send"));
        start(new Thread(this::videoLoop, "mon-video"));
        ui.postDelayed(watchdog, 250);
        ui.postDelayed(dim, DIM_AFTER_MS);
        Log.i(TAG, "monitor screen started");
    }

    private static void start(Thread t) { t.setDaemon(true); t.start(); }

    private int dp(int v) { return Math.round(v * getResources().getDisplayMetrics().density); }

    // ---------- area and picture ----------

    private void layoutArea(WindowInsets insets) {
        int w = root.getWidth(), h = root.getHeight();
        if (w <= 0 || h <= 0) return;
        int l = 0, t = 0, r = 0, b = 0;
        if (insets != null && Build.VERSION.SDK_INT >= 28) {
            DisplayCutout c = insets.getDisplayCutout();
            if (c != null) { l = c.getSafeInsetLeft(); t = c.getSafeInsetTop(); r = c.getSafeInsetRight(); b = c.getSafeInsetBottom(); }
        }
        area = MonitorArea.area(w, h, l, t, r, b);
        placePicture();
        FrameLayout.LayoutParams bl = (FrameLayout.LayoutParams) back.getLayoutParams();
        bl.setMargins(area.x + dp(6), area.y + dp(6), 0, 0);
        back.setLayoutParams(bl);
        // hello goes once the size has settled (the bars hide a moment after the start)
        ui.removeCallbacks(sendHello);
        ui.postDelayed(sendHello, AREA_SETTLE_MS);
    }

    private void placePicture() {
        if (area == null) return;
        pic = MonitorArea.picture(area, videoW, videoH);
        picRect = pic;
        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(pic.w, pic.h, Gravity.TOP | Gravity.START);
        lp.setMargins(pic.x, pic.y, 0, 0);
        view.setLayoutParams(lp);
    }

    // ---------- control channel ----------

    private ServerSocket listen(int port) throws IOException {
        IOException last = null;
        for (int i = 0; i < 20 && running; i++) {
            ServerSocket ss = new ServerSocket();
            try {
                ss.setReuseAddress(true);
                ss.bind(new InetSocketAddress(InetAddress.getByName("127.0.0.1"), port), 2);
                return ss;
            } catch (IOException e) {
                last = e; // the previous screen may still hold the port for a moment
                try { ss.close(); } catch (IOException ignored) { }
                sleep(100);
            }
        }
        throw last != null ? last : new IOException("закрыт");
    }

    private void controlLoop() {
        try {
            controlServer = listen(MonitorProto.CONTROL_PORT);
            // closed while the port was being opened: close() saw no server yet, so this thread frees it
            if (!running) { closeQuietly(controlServer); return; }
            while (running) {
                Socket s = controlServer.accept();
                s.setTcpNoDelay(true);
                Ctl c = new Ctl(s);
                // one connection waits for `auth` at a time; the proven one keeps working meanwhile
                Ctl was = pending;
                pending = c;
                if (was != null && was != ctl) closeQuietly(was.s);
                if (connectedAt == 0) connectedAt = System.currentTimeMillis();
                start(new Thread(() -> readControl(c), "mon-control-read"));
                ui.post(sendHello);
            }
        } catch (IOException e) {
            if (running) { Log.w(TAG, "control: " + e); close("control_error", false); }
        }
    }

    private void readControl(Ctl c) {
        try {
            BufferedReader in = new BufferedReader(new InputStreamReader(c.s.getInputStream(), StandardCharsets.US_ASCII), 1024);
            // the first line from the PC: `auth A` of this session; anything else — the connection is dropped
            c.s.setSoTimeout(AUTH_MS);
            String first = in.readLine();
            if (!MonitorProto.authOk(first, key)) {
                Log.w(TAG, "control: a connection without the session key dropped");
                if (pending == c) pending = null;
                closeQuietly(c.s);
                return;
            }
            c.s.setSoTimeout(0);
            synchronized (this) {
                if (!running) { closeQuietly(c.s); return; }
                c.authed = true;
                Ctl old = ctl;
                out.clear();
                ctl = c;
                if (pending == c) pending = null;
                if (old != null) closeQuietly(old.s);
            }
            String line;
            while (running && (line = in.readLine()) != null) {
                MonitorProto.Command cmd = MonitorProto.parse(line);
                if (cmd.kind == MonitorProto.Command.BYE) {
                    Log.i(TAG, "bye " + cmd.arg);
                    close("bye", false);
                    return;
                }
                if (cmd.kind == MonitorProto.Command.DEBUG) {
                    final boolean on = "1".equals(cmd.arg);
                    ui.post(() -> setDebug(on));
                }
            }
        } catch (IOException ignored) {
            // closed: below
        }
        // the current connection broke (a replaced one ends quietly)
        if (ctl == c && running) close("control_closed", false);
    }

    /**
     * First line of every control connection: the area in px, the density and this session's proof — the phone shows
     * it before the PC says anything (UI thread: the area lives here; the write goes on a thread of its own).
     */
    private void sendHello() {
        final Ctl c = pending;
        final MonitorProto.Key k = key;
        if (c == null || c.hello || k == null || area == null || area.empty()) return;
        c.hello = true;
        final String line = MonitorProto.hello(area.w, area.h, getResources().getDisplayMetrics().densityDpi, k.phone);
        start(new Thread(() -> {
            try {
                c.write(line);
                if (helloAt == 0) helloAt = System.currentTimeMillis();
            } catch (IOException e) {
                closeQuietly(c.s);
            }
        }, "mon-hello"));
    }

    /** Touches, `key`, `exit` — to the proven connection only. */
    private void senderLoop() {
        while (running) {
            String line;
            try { line = out.take(); } catch (InterruptedException e) { continue; }
            Ctl c = ctl;
            if (c == null || !c.authed || line.isEmpty()) continue;
            try {
                c.write(line);
            } catch (IOException e) {
                if (ctl == c && running) close("control_closed", false);
            }
        }
    }

    // ---------- touches ----------

    private void touch(MotionEvent e) {
        MonitorArea.Rect p = picRect;
        Ctl c = ctl;
        if (p == null || c == null || !c.authed || locked || closing) return;
        long now = System.currentTimeMillis();
        int a = e.getActionMasked();
        switch (a) {
            case MotionEvent.ACTION_DOWN:
            case MotionEvent.ACTION_POINTER_DOWN:
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_POINTER_UP: {
                int i = e.getActionIndex();
                char k = a == MotionEvent.ACTION_DOWN || a == MotionEvent.ACTION_POINTER_DOWN ? 'd' : 'u';
                put(k, e.getPointerId(i), e.getX(i), e.getY(i), p, now);
                break;
            }
            case MotionEvent.ACTION_MOVE:
                for (int i = 0; i < e.getPointerCount(); i++) put('m', e.getPointerId(i), e.getX(i), e.getY(i), p, now);
                break;
            case MotionEvent.ACTION_CANCEL:
                for (int i = 0; i < e.getPointerCount(); i++) put('u', e.getPointerId(i), e.getX(i), e.getY(i), p, now);
                break;
            default:
                return;
        }
        lastTouchAt = now;
        touchLatency = -1;
    }

    private void put(char k, int id, float x, float y, MonitorArea.Rect p, long ms) {
        if (id < 0 || id >= MonitorProto.MAX_CONTACTS) return;
        // the pad covers the whole window: picture coordinates are window coordinates minus the picture's corner
        out.offer(MonitorProto.touch(k, id, MonitorArea.fx(p, x), MonitorArea.fy(p, y), ms));
    }

    /** «← Панель»: a tap goes back; held 3 s — the debug line on / off. Its touches never reach the PC. */
    private View.OnTouchListener backTouch() {
        final boolean[] held = new boolean[1];
        final Runnable toggle = () -> { held[0] = true; setDebug(!debug); };
        return (v, e) -> {
            switch (e.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    held[0] = false;
                    ui.removeCallbacks(dim);
                    back.animate().cancel();
                    back.setAlpha(1f);
                    ui.postDelayed(toggle, DEBUG_HOLD_MS);
                    return true;
                case MotionEvent.ACTION_UP:
                    ui.removeCallbacks(toggle);
                    ui.postDelayed(dim, DIM_AFTER_MS);
                    boolean inside = e.getX() >= 0 && e.getY() >= 0 && e.getX() <= v.getWidth() && e.getY() <= v.getHeight();
                    if (!held[0] && inside) close("exit", true);
                    return true;
                case MotionEvent.ACTION_CANCEL:
                    ui.removeCallbacks(toggle);
                    ui.postDelayed(dim, DIM_AFTER_MS);
                    return true;
                default:
                    return true;
            }
        };
    }

    // ---------- video ----------

    @Override public void surfaceCreated(SurfaceHolder h) { surface = h.getSurface(); }

    @Override public void surfaceChanged(SurfaceHolder h, int f, int w, int hh) { surface = h.getSurface(); }

    @Override public void surfaceDestroyed(SurfaceHolder h) { surface = null; }

    private void videoLoop() {
        try {
            videoServer = listen(MonitorProto.VIDEO_PORT);
            if (!running) { closeQuietly(videoServer); return; }
            Socket s;
            // the first connection that shows this session's key; another app's connection is dropped
            while (true) {
                s = videoServer.accept();
                if (videoAuth(s)) break;
                Log.w(TAG, "video: a connection without the session key dropped");
                closeQuietly(s);
                if (!running) return;
            }
            // one video connection per screen: the server is not needed any more
            closeQuietly(videoServer);
            videoSock = s;
            s.setTcpNoDelay(true);
            s.setReceiveBufferSize(1 << 20);
            if (connectedAt == 0) connectedAt = System.currentTimeMillis();
            decode(new DataInputStream(new BufferedInputStream(s.getInputStream(), 1 << 16)));
            if (running) close("video_closed", false);
        } catch (IOException e) {
            if (running) { Log.w(TAG, "video: " + e); close(e instanceof MonitorProto.ProtocolException ? "video_protocol" : "video_closed", false); }
        }
    }

    /** `video P` to the PC, then its `auth A` (read byte by byte: the binary stream follows right after it). */
    private boolean videoAuth(Socket s) {
        MonitorProto.Key k = key;
        if (k == null) return false;
        try {
            s.setSoTimeout(AUTH_MS);
            OutputStream os = s.getOutputStream();
            os.write(MonitorProto.videoProof(k.phone).getBytes(StandardCharsets.US_ASCII));
            os.flush();
            boolean ok = MonitorProto.authOk(MonitorProto.readLine(s.getInputStream()), k);
            s.setSoTimeout(0);
            return ok;
        } catch (IOException e) {
            return false;
        }
    }

    /** Reads the messages; the decoder is set up from the SPS/PPS of the first key frame (and again when they change). */
    private void decode(DataInputStream in) throws IOException {
        MediaCodec codec = null;
        byte[] sps = null, pps = null;
        boolean keyAsked = false;
        long lastPts = 0;
        try {
            MonitorProto.Message m;
            while (running && (m = MonitorProto.read(in)) != null) {
                bytesIn += m.data.length + 5;
                if (m.type == MonitorProto.T_HEADER) {
                    MonitorProto.Header hd = MonitorProto.header(m.data);
                    if (hd.w != videoW || hd.h != videoH) {
                        codec = release(codec);
                        sps = null;
                        videoW = hd.w;
                        videoH = hd.h;
                        ui.post(this::placePicture);
                    }
                    if (headerAt == 0) headerAt = System.currentTimeMillis();
                    continue;
                }
                if (m.type == MonitorProto.T_STATE) {
                    final boolean l = MonitorProto.locked(m.data);
                    locked = l;
                    ui.post(() -> lockedText.setVisibility(l ? View.VISIBLE : View.GONE));
                    continue;
                }
                if (m.type != MonitorProto.T_FRAME) continue; // a newer agent: unknown messages are skipped
                if (videoW == 0) throw new MonitorProto.ProtocolException("кадр до заголовка");
                MonitorProto.Frame f = MonitorProto.frame(m.data);
                List<AnnexB.Nal> nals = AnnexB.split(f.data, f.offset, f.length);
                byte[] fs = AnnexB.find(f.data, nals, AnnexB.SPS), fp = AnnexB.find(f.data, nals, AnnexB.PPS);
                if (fs != null && fp != null && (codec == null || !java.util.Arrays.equals(fs, sps) || !java.util.Arrays.equals(fp, pps))) {
                    codec = release(codec);
                    Surface sf = surface;
                    if (sf == null || !sf.isValid()) { keyAsked = askKey(keyAsked); continue; }
                    try {
                        codec = configure(fs, fp, sf);
                        sps = fs;
                        pps = fp;
                        keyAsked = false;
                    } catch (Exception e) {
                        Log.w(TAG, "decoder: " + e);
                        codec = release(codec);
                        throw new IOException("декодер не запустился: " + e.getMessage());
                    }
                }
                if (codec == null) { keyAsked = askKey(keyAsked); continue; } // P-frames before the first key frame
                byte[] au = AnnexB.withoutParams(f.data, nals);
                if (au.length == 0) continue;
                try {
                    int idx = codec.dequeueInputBuffer(100_000);
                    if (idx < 0) continue; // the decoder is choking: this frame is dropped, the next key frame repairs
                    ByteBuffer ib = codec.getInputBuffer(idx);
                    if (ib == null || ib.capacity() < au.length) { codec.queueInputBuffer(idx, 0, 0, 0, 0); continue; }
                    ib.clear();
                    ib.put(au);
                    long pts = Math.max(lastPts + 1, f.captureUs);
                    lastPts = pts;
                    queuedAt.put(pts, System.nanoTime());
                    codec.queueInputBuffer(idx, 0, au.length, pts, 0);
                } catch (IllegalStateException e) {
                    // MediaCodec.CodecException is one: a new decoder from the next key frame
                    Log.w(TAG, "decoder failed: " + e);
                    codec = release(codec);
                    sps = null;
                    keyAsked = askKey(false);
                }
            }
        } finally {
            release(codec);
        }
    }

    /** Asks the PC for a key frame once per wait. */
    private boolean askKey(boolean asked) {
        if (!asked) out.offer(MonitorProto.KEY);
        return true;
    }

    private MediaCodec configure(byte[] sps, byte[] pps, Surface sf) throws IOException {
        MediaFormat f = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, videoW, videoH);
        f.setByteBuffer("csd-0", ByteBuffer.wrap(sps));
        f.setByteBuffer("csd-1", ByteBuffer.wrap(pps));
        f.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, MonitorProto.MAX_FRAME);
        f.setInteger("low-latency", 1);       // MediaFormat.KEY_LOW_LATENCY, Android 11+
        f.setInteger("vdec-lowlatency", 1);   // MediaTek
        MediaCodec c = createDecoder();
        try {
            c.configure(f, sf, null, 0);
            c.start();
        } catch (RuntimeException e) {
            // a picky hardware decoder (size, SPS): free it at once — phones have few decoder instances — and try
            // the system's default once; a failure is a broken video channel, not an uncaught exception
            Log.w(TAG, "decoder " + c.getName() + ": " + e);
            release(c);
            c = MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC);
            try {
                c.configure(f, sf, null, 0);
                c.start();
            } catch (RuntimeException e2) {
                release(c);
                throw new IOException("декодер: " + e2.getMessage());
            }
        }
        codecName = c.getName();
        final MediaCodec dc = c;
        start(new Thread(() -> drain(dc), "mon-drain"));
        Log.i(TAG, "decoder " + codecName + " " + videoW + "x" + videoH);
        return c;
    }

    /** A hardware AVC decoder when the list names one, otherwise whatever the system gives. */
    private static MediaCodec createDecoder() throws IOException {
        try {
            for (MediaCodecInfo i : new MediaCodecList(MediaCodecList.REGULAR_CODECS).getCodecInfos()) {
                if (i.isEncoder()) continue;
                String n = i.getName().toLowerCase(Locale.ROOT);
                // .secure: protected content only, it refuses a plain surface
                if (n.startsWith("omx.google.") || n.startsWith("c2.android.") || n.contains(".sw.") || n.endsWith(".secure")) continue;
                if (Build.VERSION.SDK_INT >= 29 && !i.isHardwareAccelerated()) continue;
                for (String t : i.getSupportedTypes()) {
                    if (t.equalsIgnoreCase(MediaFormat.MIMETYPE_VIDEO_AVC)) return MediaCodec.createByCodecName(i.getName());
                }
            }
        } catch (RuntimeException ignored) {
            // the list is broken on some firmwares
        }
        return MediaCodec.createDecoderByType(MediaFormat.MIMETYPE_VIDEO_AVC);
    }

    /** Separate output thread: a ready frame is shown at once, not when the next input comes. */
    private void drain(MediaCodec c) {
        MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        try {
            while (running) {
                int o = c.dequeueOutputBuffer(info, 20_000);
                if (o < 0) continue;
                Long t0 = queuedAt.remove(info.presentationTimeUs);
                c.releaseOutputBuffer(o, true);
                frames++;
                long now = System.currentTimeMillis();
                if (t0 != null) { decSumUs += (System.nanoTime() - t0) / 1000; decN++; }
                if (lastTouchAt != 0 && touchLatency < 0 && t0 != null) touchLatency = now - lastTouchAt;
            }
        } catch (RuntimeException ignored) {
            // the decoder was released: the thread ends
        }
    }

    private MediaCodec release(MediaCodec c) {
        if (c == null) return null;
        try { c.stop(); } catch (RuntimeException ignored) { }
        try { c.release(); } catch (RuntimeException ignored) { }
        queuedAt.clear();
        return null;
    }

    // ---------- debug line ----------

    private void setDebug(boolean on) {
        debug = on;
        debugLine.setVisibility(on ? View.VISIBLE : View.GONE);
        ui.removeCallbacks(stats);
        if (on) showStats();
    }

    private int lastFrames, lastBytes;

    private void showStats() {
        int f = frames, b = bytesIn;
        long n = decN, sum = decSumUs;
        decN = 0;
        decSumUs = 0;
        String t = String.format(Locale.US, "%d к/с · %.1f Мбит/с · декодер %s мс · касание→кадр %s · %s · %dx%d",
                f - lastFrames, (b - lastBytes) * 8 / 1e6, n > 0 ? String.valueOf(sum / n / 1000) : "-",
                touchLatency >= 0 ? "~" + touchLatency + " мс" : "-", codecName, videoW, videoH);
        lastFrames = f;
        lastBytes = b;
        if (debug) {
            debugLine.setText(t);
            ui.removeCallbacks(stats);
            ui.postDelayed(stats, 1000);
        }
    }

    // ---------- closing ----------

    /**
     * Back to the panel, once. sendExit: the person left (the button, Back, the screen went off) — the PC is told
     * `exit` before the channels close.
     */
    private void close(final String why, final boolean sendExit) {
        synchronized (this) {
            if (closing) return;
            closing = true;
        }
        Log.i(TAG, "monitor closes: " + why);
        final Ctl c = ctl, p = pending;
        Thread t = new Thread(() -> {
            if (sendExit && c != null && c.authed) {
                // `exit` first (the PC learns why), but a hung PC must not hold the sockets, the decoder and the ports:
                // the write gets half a second, then everything is closed anyway (that also ends a stuck write)
                Thread w = new Thread(() -> {
                    try { c.write(MonitorProto.EXIT); } catch (IOException ignored) { }
                }, "mon-exit");
                w.setDaemon(true);
                w.start();
                try { w.join(EXIT_WAIT_MS); } catch (InterruptedException ignored) { }
            }
            running = false;
            out.offer(""); // wakes the sender
            closeQuietly(videoServer);
            closeQuietly(controlServer);
            closeQuietly(videoSock);
            if (c != null) closeQuietly(c.s);
            if (p != null) closeQuietly(p.s);
        }, "mon-close");
        t.setDaemon(true);
        t.start();
        ui.post(() -> {
            ui.removeCallbacksAndMessages(null);
            if (!isFinishing()) {
                // the panel of the selected PC (MainActivity is singleTask: brought to the front, no reload)
                Intent i = new Intent(this, MainActivity.class);
                i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_REORDER_TO_FRONT);
                try { startActivity(i); } catch (RuntimeException ignored) { }
                finish();
            }
        });
    }

    private static void closeQuietly(java.io.Closeable c) {
        if (c == null) return;
        try { c.close(); } catch (IOException ignored) { }
    }

    private static void sleep(long ms) {
        try { Thread.sleep(ms); } catch (InterruptedException ignored) { }
    }

    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() { close("exit", true); }

    /** The screen went off or the person left the screen: the monitor is off (spec «Монитор», section 3). */
    @Override
    protected void onStop() {
        super.onStop();
        if (!isChangingConfigurations()) close("stop", true);
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) Screen.immersive(this);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        // the agent started the screen again while it is open: the same screen, new connections replace the old ones
        // once they show the new session's key
        MonitorProto.Key k = MonitorProto.key(intent == null ? null : intent.getStringExtra("key"));
        if (k != null) key = k;
    }

    @Override
    protected void onDestroy() {
        close("destroy", false);
        super.onDestroy();
    }
}
