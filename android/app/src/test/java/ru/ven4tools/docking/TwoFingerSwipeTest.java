package ru.ven4tools.docking;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

/** 1.4: two fingers left / right switch the PC; one finger and three fingers do not. */
public class TwoFingerSwipeTest {
    private static final float MIN = 100f;

    /** One event: finger 0 at (x0, y0), finger 1 at (x1, y1). */
    private static int ev(TwoFingerSwipe s, int action, int count, float x0, float y0, float x1, float y1) {
        return s.feed(action, count, new float[]{x0, x1}, new float[]{y0, y1});
    }

    /** Two fingers down at y=300 (x 400 and 500). */
    private static void twoDown(TwoFingerSwipe s) {
        ev(s, TwoFingerSwipe.DOWN, 1, 400, 300, 0, 0);
        ev(s, TwoFingerSwipe.POINTER_DOWN, 2, 400, 300, 500, 300);
    }

    @Test
    public void leftIsNextRightIsPrevious() {
        TwoFingerSwipe s = new TwoFingerSwipe(MIN);
        twoDown(s);
        assertEquals(0, ev(s, TwoFingerSwipe.MOVE, 2, 350, 302, 450, 301));
        assertEquals(TwoFingerSwipe.NEXT, ev(s, TwoFingerSwipe.MOVE, 2, 280, 310, 380, 305));
        assertTrue(s.consumed());
        // fires once per gesture
        assertEquals(0, ev(s, TwoFingerSwipe.MOVE, 2, 100, 310, 200, 305));
        ev(s, TwoFingerSwipe.POINTER_UP, 2, 100, 310, 200, 305);
        ev(s, TwoFingerSwipe.UP, 1, 200, 305, 0, 0);
        s.endIfUp(TwoFingerSwipe.UP);
        assertFalse(s.consumed());

        twoDown(s);
        assertEquals(TwoFingerSwipe.PREV, ev(s, TwoFingerSwipe.MOVE, 2, 520, 290, 630, 295));
    }

    @Test
    public void belowTheThresholdNothingHappens() {
        TwoFingerSwipe s = new TwoFingerSwipe(MIN);
        twoDown(s);
        assertEquals(0, ev(s, TwoFingerSwipe.MOVE, 2, 310, 300, 410, 300));
        assertFalse(s.consumed());
    }

    @Test
    public void oneFingerNeverSwitches() {
        TwoFingerSwipe s = new TwoFingerSwipe(MIN);
        ev(s, TwoFingerSwipe.DOWN, 1, 800, 300, 0, 0);
        for (int x = 800; x >= 0; x -= 50) assertEquals(0, ev(s, TwoFingerSwipe.MOVE, 1, x, 300, 0, 0));
        ev(s, TwoFingerSwipe.UP, 1, 0, 300, 0, 0);
        assertFalse(s.consumed());
    }

    @Test
    public void fingersApartArePinchNotSwitch() {
        TwoFingerSwipe s = new TwoFingerSwipe(MIN);
        twoDown(s);
        assertEquals(0, ev(s, TwoFingerSwipe.MOVE, 2, 200, 300, 700, 300));
    }

    @Test
    public void mostlyVerticalIsNotASwitch() {
        TwoFingerSwipe s = new TwoFingerSwipe(MIN);
        twoDown(s);
        assertEquals(0, ev(s, TwoFingerSwipe.MOVE, 2, 280, 600, 380, 600));
    }

    @Test
    public void onlyOneFingerFarEnoughIsNotASwitch() {
        TwoFingerSwipe s = new TwoFingerSwipe(MIN);
        twoDown(s);
        assertEquals(0, ev(s, TwoFingerSwipe.MOVE, 2, 200, 300, 460, 300));
    }

    @Test
    public void threeFingersCancelTheGesture() {
        TwoFingerSwipe s = new TwoFingerSwipe(MIN);
        twoDown(s);
        ev(s, TwoFingerSwipe.POINTER_DOWN, 3, 400, 300, 500, 300);
        assertEquals(0, ev(s, TwoFingerSwipe.MOVE, 3, 100, 300, 200, 300));
        // back to two fingers: no switch until a new two-finger start
        ev(s, TwoFingerSwipe.POINTER_UP, 3, 100, 300, 200, 300);
        assertEquals(0, ev(s, TwoFingerSwipe.MOVE, 2, 0, 300, 50, 300));
    }

    @Test
    public void cancelResets() {
        TwoFingerSwipe s = new TwoFingerSwipe(MIN);
        twoDown(s);
        ev(s, TwoFingerSwipe.CANCEL, 2, 400, 300, 500, 300);
        assertEquals(0, ev(s, TwoFingerSwipe.MOVE, 2, 100, 300, 200, 300));
    }
}
