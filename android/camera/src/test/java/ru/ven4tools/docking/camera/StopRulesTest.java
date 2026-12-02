package ru.ven4tools.docking.camera;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNull;

import org.junit.Test;

public class StopRulesTest {
    private static final long T0 = 1_000_000;

    private static String at(long sinceStart, long silence, float temp, int pct, boolean charging, boolean screen) {
        long now = T0 + sinceStart;
        return StopRules.check(now, T0, now - silence, temp, pct, charging, screen);
    }

    @Test
    public void runsWhileAllIsWell() {
        assertNull(at(5000, 0, 35f, 80, false, true));
        assertNull(at(5000, 9999, Float.NaN, -1, false, true));
        assertNull(at(StopRules.MAX_RUN_MS - 1, 0, 44.9f, 15, false, true));
    }

    @Test
    public void tenSecondsWithoutThePc() {
        assertEquals(StopRules.NO_LINK, at(20_000, 10_000, 30f, 90, true, true));
    }

    @Test
    public void heatAndBattery() {
        assertEquals(StopRules.HOT, at(1000, 0, 45f, 90, true, true));
        assertEquals(StopRules.LOW, at(1000, 0, 30f, 14, false, true));
        assertNull("charging", at(1000, 0, 30f, 14, true, true));
        assertNull("unknown level", at(1000, 0, 30f, -1, false, true));
    }

    @Test
    public void fourHoursAndTheScreen() {
        assertEquals(StopRules.TOO_LONG, at(StopRules.MAX_RUN_MS, 0, 30f, 90, true, true));
        assertEquals(StopRules.SCREEN_OFF, at(1000, 0, 30f, 90, true, false));
    }

    @Test
    public void screenFirstThenLink() {
        // several reasons at once: the first one in the list is reported
        assertEquals(StopRules.SCREEN_OFF, at(StopRules.MAX_RUN_MS, 60_000, 50f, 5, false, false));
        assertEquals(StopRules.NO_LINK, at(StopRules.MAX_RUN_MS, 60_000, 50f, 5, false, true));
    }
}
