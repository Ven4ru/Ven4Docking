package ru.ven4tools.docking;

import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.util.Log;

/**
 * 1.4: the code of the USB match from the agent (`adb shell am broadcast -n ru.ven4tools.docking/.UsbProbeReceiver
 * --es nonce <32 hex>`). Exported without a permission: adb's shell has none to hold. Whoever sends a code only makes
 * the launcher pass it to its own paired PCs — no token leaves to anyone else, nothing is answered back.
 */
public class UsbProbeReceiver extends BroadcastReceiver {
    private static final long MIN_GAP_MS = 500;
    private static long lastAt;

    @Override
    public void onReceive(Context context, Intent intent) {
        final String nonce = intent == null ? null : intent.getStringExtra("nonce");
        if (!UsbProbe.validNonce(nonce)) return;
        synchronized (UsbProbeReceiver.class) {
            long now = System.currentTimeMillis();
            if (now - lastAt < MIN_GAP_MS) return; // a flood of codes is not from the agent
            lastAt = now;
        }
        final Prefs prefs = new Prefs(context.getApplicationContext());
        final PendingResult pending = goAsync();
        Thread t = new Thread(() -> {
            try {
                String id = UsbProbe.send(UsbProbe.targets(prefs.pcs(), prefs.activeId()), nonce,
                        (url, token, json) -> Http.postJson(url, token, json, UsbProbe.TIMEOUT_MS).code);
                Log.i(Rediscovery.TAG, "usb probe: " + (id == null ? "no PC took the code" : "taken by PC " + id));
            } finally {
                pending.finish();
            }
        }, "usb-probe");
        t.start();
    }
}
