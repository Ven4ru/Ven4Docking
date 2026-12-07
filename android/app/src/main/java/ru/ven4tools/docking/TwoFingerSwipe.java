package ru.ven4tools.docking;

/**
 * 1.4: a swipe with two fingers left / right switches the PC (spec «Несколько ПК», section 4). One finger keeps
 * paging the panel, three and more fingers are not a switch. Pure Java: fed with the action and the pointer positions
 * of a MotionEvent (action codes as in MotionEvent).
 */
final class TwoFingerSwipe {
    static final int DOWN = 0, UP = 1, MOVE = 2, CANCEL = 3, POINTER_DOWN = 5, POINTER_UP = 6;
    /** Fingers moved left: the next PC. */
    static final int NEXT = 1;
    /** Fingers moved right: the previous PC. */
    static final int PREV = -1;

    private final float minDx;
    private boolean armed, fired;
    private float x0a, y0a, x0b, y0b;

    /** minDx: how far both fingers must go (px), e.g. a fifth of the screen width. */
    TwoFingerSwipe(float minDx) { this.minDx = minDx; }

    /** The gesture took over: the panel must not get the rest of it. */
    boolean consumed() { return fired; }

    /**
     * One event. count — pointers in the event (as MotionEvent.getPointerCount(): on POINTER_UP the lifting finger
     * is still counted). xs/ys — positions of the first two pointers. Returns NEXT, PREV or 0.
     */
    int feed(int action, int count, float[] xs, float[] ys) {
        switch (action) {
            case DOWN:
                armed = false;
                fired = false;
                return 0;
            case POINTER_DOWN:
                if (count == 2 && !fired) {
                    armed = true;
                    x0a = xs[0]; y0a = ys[0]; x0b = xs[1]; y0b = ys[1];
                } else {
                    armed = false; // a third finger: not a switch
                }
                return 0;
            case MOVE:
                if (!armed || count != 2) return 0;
                float dxa = xs[0] - x0a, dxb = xs[1] - x0b;
                float dya = ys[0] - y0a, dyb = ys[1] - y0b;
                // both fingers the same way, far enough, mostly sideways
                if (Math.signum(dxa) != Math.signum(dxb)) return 0;
                if (Math.abs(dxa) < minDx || Math.abs(dxb) < minDx) return 0;
                if (Math.abs(dxa) < 1.5f * Math.abs(dya) || Math.abs(dxb) < 1.5f * Math.abs(dyb)) return 0;
                armed = false;
                fired = true;
                return dxa < 0 ? NEXT : PREV;
            case POINTER_UP:
                armed = false;
                return 0;
            case UP:
            case CANCEL:
                armed = false;
                return 0;
            default:
                return 0;
        }
    }

    /** After UP / CANCEL the next gesture starts clean. */
    void endIfUp(int action) {
        if (action == UP || action == CANCEL) fired = false;
    }
}
