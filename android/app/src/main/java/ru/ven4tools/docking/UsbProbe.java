package ru.ven4tools.docking;

import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;

/**
 * 1.4: which USB cable is which phone (spec «Монитор» 6.1, «Несколько ПК» 5). The agent of the PC at the other end
 * of the cable sends a one-time code over adb (`am broadcast … UsbProbeReceiver --es nonce <32 hex>`); the code comes
 * without an address, so the launcher sends it to every paired PC of its list with that PC's token
 * (`POST /api/v1/monitor/probe`). Only the agent that made the code answers 200; the others say 404 — that is normal.
 */
final class UsbProbe {
    static final String PATH = "api/v1/monitor/probe";
    /** The code lives 10 s on the agent: all PCs are asked at once, each for at most this long. */
    static final int TIMEOUT_MS = 3000;
    static final long WAIT_MS = 8000;

    /** POST with the PC's token; returns the HTTP code. */
    interface Post { int post(String url, String token, String json) throws Exception; }

    private UsbProbe() { }

    /** Exactly 32 hex digits (16 random bytes); anything else is ignored. */
    static boolean validNonce(String n) {
        if (n == null || n.length() != 32) return false;
        for (int i = 0; i < n.length(); i++) {
            char c = n.charAt(i);
            if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'))) return false;
        }
        return true;
    }

    /** Paired PCs to ask, the selected one first. */
    static List<PcList.Pc> targets(List<PcList.Pc> pcs, String activeId) {
        List<PcList.Pc> out = new ArrayList<>();
        for (PcList.Pc p : pcs) if (p.paired() && p.id.equals(activeId)) out.add(p);
        for (PcList.Pc p : pcs) if (p.paired() && !p.id.equals(activeId)) out.add(p);
        return out;
    }

    static String body(String nonce) { return "{\"nonce\":\"" + nonce.toLowerCase(java.util.Locale.ROOT) + "\"}"; }

    /**
     * Sends the code to every target in parallel; returns the id of the PC that accepted it (200) or null.
     * Blocking, at most WAIT_MS.
     */
    static String send(List<PcList.Pc> targets, String nonce, Post post) {
        if (!validNonce(nonce) || targets.isEmpty()) return null;
        final String json = body(nonce);
        final AtomicReference<String> accepted = new AtomicReference<>();
        final CountDownLatch done = new CountDownLatch(targets.size());
        for (final PcList.Pc p : targets) {
            Thread t = new Thread(() -> {
                try {
                    if (post.post(p.baseUrl + PATH, p.token, json) == 200) accepted.compareAndSet(null, p.id);
                } catch (Exception ignored) {
                    // that PC is away: it did not make the code anyway
                } finally {
                    done.countDown();
                }
            }, "usb-probe");
            t.setDaemon(true);
            t.start();
        }
        try {
            long end = System.currentTimeMillis() + WAIT_MS;
            while (accepted.get() == null && done.getCount() > 0 && System.currentTimeMillis() < end) {
                done.await(50, TimeUnit.MILLISECONDS);
            }
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
        return accepted.get();
    }
}
