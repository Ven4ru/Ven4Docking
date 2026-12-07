package ru.ven4tools.docking;

/**
 * 1.4 «Монитор»: when the monitor screen gives up waiting and goes back to the panel (SEAMS §5: «нет видео 3 с с
 * момента старта»). The agent connects to the control channel right after `am start`, then switches the driver's
 * screen on (RELOAD_DRIVER may take up to 10 s, spec 4.2) and only then sends video. So:
 * no connection from the PC 3 s after the screen started listening → close; the video header has not come
 * {@link #HEADER_MS} after `hello` → close. After the header frames come only on changes (a still picture sends
 * nothing), so silence is not an error then; a broken channel is.
 */
final class MonitorRules {
    static final long CONNECT_MS = 3000;
    static final long HEADER_MS = 15000;

    private MonitorRules() { }

    /**
     * Times in ms (0 — not yet): listening since, first connection from the PC, hello sent, header received.
     * Returns the reason to close or null.
     */
    static String check(long now, long listenAt, long connectedAt, long helloAt, long headerAt) {
        if (listenAt == 0 || headerAt != 0) return null;
        if (connectedAt == 0) return now - listenAt >= CONNECT_MS ? "no_video" : null;
        if (helloAt != 0 && now - helloAt >= HEADER_MS) return "no_video";
        // connected, but hello could not go (no area yet): the same 3 s + the header time at most
        if (helloAt == 0 && now - connectedAt >= CONNECT_MS + HEADER_MS) return "no_video";
        return null;
    }
}
