package ru.ven4tools.docking;

/**
 * 1.4 «Монитор»: where the picture goes. The area is the window without the camera cut-out and the system bars
 * (its size goes to the PC in `hello`); the picture (the monitor's resolution, rounded down by the agent) is drawn
 * 1:1 in the middle of the area, the rest are black bars. Touches are fractions of the picture.
 */
final class MonitorArea {
    /** A rectangle: left, top, width, height (px). */
    static final class Rect {
        final int x, y, w, h;
        Rect(int x, int y, int w, int h) { this.x = x; this.y = y; this.w = w; this.h = h; }
        boolean empty() { return w <= 0 || h <= 0; }
        @Override public String toString() { return x + "," + y + " " + w + "x" + h; }
    }

    private MonitorArea() { }

    /** The window (w×h) without the insets of the cut-out / bars on each side. */
    static Rect area(int w, int h, int left, int top, int right, int bottom) {
        int l = Math.max(0, left), t = Math.max(0, top), r = Math.max(0, right), b = Math.max(0, bottom);
        return new Rect(l, t, Math.max(0, w - l - r), Math.max(0, h - t - b));
    }

    /**
     * The picture of size vw×vh in the area: 1:1 and centred when it fits (the usual case: the agent rounds the
     * area down to a multiple of 8 × 2), otherwise scaled down with the aspect kept.
     */
    static Rect picture(Rect area, int vw, int vh) {
        if (area.empty() || vw <= 0 || vh <= 0) return area;
        int w = vw, h = vh;
        if (w > area.w || h > area.h) {
            // integer arithmetic: 1920×1080 in 1600×720 is exactly 1280×720
            if ((long) area.w * vh <= (long) area.h * vw) {
                w = area.w;
                h = (int) Math.max(1, (long) vh * area.w / vw);
            } else {
                h = area.h;
                w = (int) Math.max(1, (long) vw * area.h / vh);
            }
        }
        return new Rect(area.x + (area.w - w) / 2, area.y + (area.h - h) / 2, w, h);
    }

    /** Window x → fraction 0..1 of the picture (a finger on a black bar is held at the edge). */
    static float fx(Rect pic, float x) { return pic.w <= 0 ? 0f : MonitorProto.clamp01((x - pic.x) / pic.w); }

    static float fy(Rect pic, float y) { return pic.h <= 0 ? 0f : MonitorProto.clamp01((y - pic.y) / pic.h); }

    /** What the agent will make of the area (spec 4.2): width down to a multiple of 8, height to 2. */
    static int roundW(int w) { return w / 8 * 8; }

    static int roundH(int h) { return h / 2 * 2; }
}
