package ru.ven4tools.docking;

import android.Manifest;
import android.app.Activity;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.Message;
import android.os.Messenger;
import android.os.RemoteException;
import android.os.SystemClock;

import java.util.ArrayList;
import java.util.List;

/**
 * The launcher's side of the optional camera module (spec 1.3, sections 3 and 11). The launcher has
 * no CAMERA permission: it finds the module through PackageManager, binds to its CameraService
 * (signature permission CAMERA_MODULE) only while the camera is on and hands it the agent's address
 * and token. The first start without CAMERA opens the module's transparent permission activity.
 * start/stop/onResume/onPause run on the UI thread; moduleJson/stateJson from any thread.
 */
final class CameraLink {
    static final String PKG = "ru.ven4tools.docking.camera";
    private static final String SERVICE = PKG + ".CameraService";
    private static final String PERMISSION_ACTIVITY = PKG + ".PermissionActivity";
    static final int MSG_START = 1, MSG_STOP = 2, MSG_STATE = 3;
    /** The start number lives 30 s on the agent: a slow answer to the permission question loses it. */
    private static final long PENDING_MS = 25_000;
    /** Binding must answer quickly; a module that never connects is reported. */
    private static final long BIND_TIMEOUT_MS = 8_000;

    private final Activity act;
    private final Handler ui = new Handler(Looper.getMainLooper());
    private final Messenger replies = new Messenger(new Handler(Looper.getMainLooper(), this::onReply));
    private Messenger service;
    private boolean bound;
    private Bundle pending;
    private long pendingAt;
    private boolean asking;
    private volatile String state = "off";
    private volatile String error;
    private volatile int fps;
    private volatile List<CameraBridge.Cam> cameras;

    private final Runnable bindTimeout = () -> {
        if (service == null && bound) { unbind(); set("error", "модуль камеры не отвечает"); }
    };

    private final ServiceConnection conn = new ServiceConnection() {
        @Override
        public void onServiceConnected(ComponentName name, IBinder binder) {
            ui.removeCallbacks(bindTimeout);
            service = new Messenger(binder);
            Bundle b = pending;
            pending = null;
            if (b == null) { stop(); return; } // stopped while binding
            Message m = Message.obtain(null, MSG_START);
            m.setData(b);
            m.replyTo = replies;
            try {
                service.send(m);
            } catch (RemoteException e) {
                unbind();
                set("error", "модуль камеры не отвечает");
            }
        }

        @Override
        public void onServiceDisconnected(ComponentName name) {
            // the module's process died (or was updated): the camera is off
            service = null;
            unbind();
            if (isRunning()) set("error", "модуль камеры остановился");
        }
    };

    CameraLink(Activity act) { this.act = act; }

    // ---------- module info ----------

    boolean installed() { return packageInfo() != null; }

    private PackageInfo packageInfo() {
        try {
            return act.getPackageManager().getPackageInfo(PKG, 0);
        } catch (PackageManager.NameNotFoundException e) {
            return null;
        }
    }

    /** Has the module the CAMERA permission (asked by the module itself on the first start)? */
    boolean permitted() {
        return act.getPackageManager().checkPermission(Manifest.permission.CAMERA, PKG) == PackageManager.PERMISSION_GRANTED;
    }

    /** cameraModule() of the bridge. The camera list needs no permission (ids and facing only). */
    String moduleJson() {
        PackageInfo pi = packageInfo();
        List<CameraBridge.Cam> cams = cameras;
        if (pi != null && cams == null) {
            cams = new ArrayList<>();
            try {
                CameraManager cm = (CameraManager) act.getSystemService(Context.CAMERA_SERVICE);
                if (cm != null) {
                    for (String id : cm.getCameraIdList()) {
                        Integer f = cm.getCameraCharacteristics(id).get(CameraCharacteristics.LENS_FACING);
                        cams.add(new CameraBridge.Cam(id, f != null && f == CameraCharacteristics.LENS_FACING_FRONT ? "front" : "back"));
                    }
                }
            } catch (Exception ignored) {
                // no camera service: an empty list
            }
            // the cameras of a phone do not change: asked once (each query is logged by the camera service)
            if (!cams.isEmpty()) cameras = cams;
        }
        return CameraBridge.module(pi != null, pi == null ? null : pi.versionName, pi != null && permitted(), cams);
    }

    String stateJson() { return CameraBridge.state(state, error, fps); }

    boolean isRunning() { return "starting".equals(state) || "on".equals(state); }

    // ---------- start / stop (UI thread) ----------

    /** Hands the start to the module; false when it cannot even begin. */
    boolean start(CameraBridge.Start s, String base, String token) {
        if (isRunning()) return false; // one camera at a time
        String url = CameraBridge.wsUrl(base);
        if (url == null || token == null || token.isEmpty()) { set("error", "телефон не привязан"); return false; }
        if (!installed()) { set("error", "модуль камеры не установлен"); return false; }
        Bundle b = new Bundle();
        b.putString("url", url);
        b.putString("token", token);
        b.putString("start", s.start);
        b.putString("quality", s.quality);
        b.putString("camera", s.camera);
        pending = b;
        pendingAt = SystemClock.elapsedRealtime();
        set("starting", null);
        if (!permitted()) {
            // the module asks for CAMERA in its own transparent activity; the answer is checked in onResume
            asking = true;
            try {
                act.startActivity(new Intent().setClassName(PKG, PERMISSION_ACTIVITY).addFlags(Intent.FLAG_ACTIVITY_NO_ANIMATION));
            } catch (RuntimeException e) {
                asking = false;
                pending = null;
                set("error", "модуль камеры недоступен");
                return false;
            }
            return true;
        }
        return bind();
    }

    private boolean bind() {
        int flags = Context.BIND_AUTO_CREATE;
        // Android 10+: the module gets the launcher's while-in-use right to use the camera
        if (Build.VERSION.SDK_INT >= 29) flags |= Context.BIND_INCLUDE_CAPABILITIES;
        boolean ok;
        try {
            ok = act.bindService(new Intent().setClassName(PKG, SERVICE), conn, flags);
        } catch (SecurityException e) {
            ok = false;
        }
        bound = true; // even a failed bindService must be unbound
        if (!ok) {
            unbind();
            pending = null;
            set("error", "модуль камеры недоступен (переустановите его из Ven4Docking на ПК)");
            return false;
        }
        ui.removeCallbacks(bindTimeout);
        ui.postDelayed(bindTimeout, BIND_TIMEOUT_MS);
        return true;
    }

    /** Switches the camera off: MSG_STOP, then the unbind (the module stops on either). */
    void stop() {
        pending = null;
        asking = false;
        ui.removeCallbacks(bindTimeout);
        Messenger s = service;
        if (s != null) {
            try { s.send(Message.obtain(null, MSG_STOP)); } catch (RemoteException ignored) { }
        }
        unbind();
        if (isRunning()) set("off", null);
    }

    private void unbind() {
        service = null;
        if (!bound) return;
        bound = false;
        try { act.unbindService(conn); } catch (IllegalArgumentException ignored) { }
    }

    /** Back on screen: the answer to the permission question decides. */
    void onResume() {
        if (!asking) return;
        asking = false;
        if (pending == null) return;
        if (permitted() && SystemClock.elapsedRealtime() - pendingAt < PENDING_MS) {
            bind();
        } else {
            pending = null;
            set("error", permitted() ? "долгий ответ — включите камеру ещё раз" : "нет разрешения на камеру");
        }
    }

    /** The launcher left the screen (or the screen went off): the camera stops, except under its own permission question. */
    void onPause() {
        if (asking) return;
        stop();
    }

    private boolean onReply(Message m) {
        if (m.what != MSG_STATE) return false;
        Bundle b = m.getData();
        String st = b.getString("state", "off");
        fps = b.getInt("fps", 0);
        set(st, b.getString("error"));
        // the module is off: let it go, its process may end
        if (!"starting".equals(st) && !"on".equals(st)) unbind();
        return true;
    }

    private void set(String st, String why) {
        error = why;
        state = st;
    }
}
