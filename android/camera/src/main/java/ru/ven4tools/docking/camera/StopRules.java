package ru.ven4tools.docking.camera;

/**
 * When the camera must switch itself off (spec 1.3, section 2) — the conditions the module sees.
 * Pure function: the service feeds it the time, the link and the battery every second.
 * (The PC side — no consumer for 60 s — arrives as {"op":"stop"}; the launcher leaving the screen
 * arrives as MSG_STOP or an unbind.)
 */
final class StopRules {
    static final long LINK_SILENCE_MS = 10_000;
    static final long MAX_RUN_MS = 4 * 3600_000L;
    static final float HOT_C = 45f;
    static final int LOW_PCT = 15;

    static final String NO_LINK = "нет связи с ПК";
    static final String HOT = "телефон перегрелся";
    static final String LOW = "мало заряда";
    static final String TOO_LONG = "прошло 4 часа";
    static final String SCREEN_OFF = "экран погас";

    private StopRules() { }

    /**
     * @param now        current time (ms, monotonic)
     * @param startedAt  when the camera was switched on
     * @param lastLinkAt last sign of life from the PC (handshake, pong, any message)
     * @param tempC      battery temperature, NaN when unknown
     * @param pct        battery level 0–100, negative when unknown
     * @param charging   on a charger
     * @param screenOn   the screen is on
     * @return the reason to switch off, or null to go on
     */
    static String check(long now, long startedAt, long lastLinkAt, float tempC, int pct, boolean charging, boolean screenOn) {
        if (!screenOn) return SCREEN_OFF;
        if (now - lastLinkAt >= LINK_SILENCE_MS) return NO_LINK;
        if (!Float.isNaN(tempC) && tempC >= HOT_C) return HOT;
        if (pct >= 0 && pct < LOW_PCT && !charging) return LOW;
        if (now - startedAt >= MAX_RUN_MS) return TOO_LONG;
        return null;
    }
}
