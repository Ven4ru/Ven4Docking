package ru.ven4tools.docking.camera;

import org.json.JSONException;
import org.json.JSONObject;

/**
 * Phone → agent stream (spec 1.3, sections 4 and 11), without Android APIs except org.json.
 * First message: text JSON with the one-time start number. Then binary frames:
 * 1 byte of flags (bit 0 — key frame), 8 bytes of frame time (µs, big-endian), H.264 Annex-B.
 */
final class Protocol {
    static final int FLAG_KEY = 1;
    static final int HEADER = 9;
    /** The agent breaks the connection on a frame over 1 MB. */
    static final int MAX_FRAME = 1024 * 1024;

    private Protocol() { }

    /** What the module can stream. */
    static final class Mode {
        final int w, h, fps, kbps;
        final String name;

        Mode(String name, int w, int h, int fps, int kbps) {
            this.name = name;
            this.w = w;
            this.h = h;
            this.fps = fps;
            this.kbps = kbps;
        }
    }

    static final Mode HD = new Mode("720p30", 1280, 720, 30, 2500);
    static final Mode SD = new Mode("480p15", 640, 480, 15, 1000);

    /**
     * Mode for the asked quality: 720p30 when both the encoder and the camera can, otherwise 480p15,
     * null — the camera is not supported. "480p15" asked → 480p15 only.
     */
    static Mode pick(String quality, boolean canHd, boolean canSd) {
        if (!"480p15".equals(quality) && canHd) return HD;
        return canSd ? SD : null;
    }

    /** The first message. */
    static String hello(String start, Mode m, String cameraId, int rotation) {
        try {
            return new JSONObject()
                    .put("v", 1)
                    .put("start", start)
                    .put("codec", "h264")
                    .put("w", m.w)
                    .put("h", m.h)
                    .put("fps", m.fps)
                    .put("camera", cameraId)
                    .put("rotation", rotation)
                    .toString();
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Flags + time: the 9 bytes in front of every frame. */
    static byte[] header(boolean key, long ptsUs) {
        byte[] h = new byte[HEADER];
        h[0] = (byte) (key ? FLAG_KEY : 0);
        for (int i = 0; i < 8; i++) h[1 + i] = (byte) (ptsUs >>> (56 - 8 * i));
        return h;
    }

    /** A whole binary message: header, SPS/PPS in front of a key frame (config may be null), the frame. */
    static byte[] packet(boolean key, long ptsUs, byte[] config, byte[] data, int off, int len) {
        int cfg = key && config != null ? config.length : 0;
        byte[] out = new byte[HEADER + cfg + len];
        System.arraycopy(header(key, ptsUs), 0, out, 0, HEADER);
        if (cfg > 0) System.arraycopy(config, 0, out, HEADER, cfg);
        System.arraycopy(data, off, out, HEADER + cfg, len);
        return out;
    }

    /** True when the frame data starts with an Annex-B start code (00 00 01 or 00 00 00 01). */
    static boolean annexB(byte[] b, int off, int len) {
        if (len >= 4 && b[off] == 0 && b[off + 1] == 0 && b[off + 2] == 0 && b[off + 3] == 1) return true;
        return len >= 3 && b[off] == 0 && b[off + 1] == 0 && b[off + 2] == 1;
    }

    /**
     * Does the frame start a picture that decodes on its own: an IDR slice, or a first slice of type I
     * (the software encoders answer a sync request with a non-IDR I frame and no key flag)?
     */
    static boolean startsClean(byte[] b, int off, int len) {
        int end = off + len;
        int i = off;
        while (i + 3 < end) {
            // next start code 00 00 01
            if (b[i] != 0 || b[i + 1] != 0 || b[i + 2] != 1) { i++; continue; }
            int nal = i + 3;
            int type = b[nal] & 0x1F;
            if (type == 5) return true;
            if (type == 1) return sliceIsIntra(b, nal + 1, end);
            i = nal;
        }
        return false;
    }

    /** first_mb_in_slice == 0 and slice_type I / SI (exp-Golomb, emulation prevention bytes skipped). */
    private static boolean sliceIsIntra(byte[] b, int from, int end) {
        int[] pos = {from * 8};
        int firstMb = ue(b, pos, end);
        int type = ue(b, pos, end);
        return firstMb == 0 && type >= 0 && (type % 5 == 2 || type % 5 == 4);
    }

    /** Reads ue(v) at the bit position pos[0]; -1 when the data ends. Header bytes have no 00 00 03 so close to the start. */
    private static int ue(byte[] b, int[] pos, int end) {
        int zeros = 0;
        while (true) {
            int bit = bit(b, pos, end);
            if (bit < 0 || zeros > 31) return -1;
            if (bit == 1) break;
            zeros++;
        }
        int v = 0;
        for (int k = 0; k < zeros; k++) {
            int bit = bit(b, pos, end);
            if (bit < 0) return -1;
            v = (v << 1) | bit;
        }
        return (1 << zeros) - 1 + v;
    }

    private static int bit(byte[] b, int[] pos, int end) {
        int byteAt = pos[0] >>> 3;
        if (byteAt >= end) return -1;
        int v = (b[byteAt] >>> (7 - (pos[0] & 7))) & 1;
        pos[0]++;
        return v;
    }

    /** An order from the agent: {"op":"key"}, {"op":"stop","reason":"…"}, {"op":"rate","kbps":N}. */
    static final class Op {
        final String op;
        final String reason;
        final int kbps;

        Op(String op, String reason, int kbps) {
            this.op = op;
            this.reason = reason;
            this.kbps = kbps;
        }
    }

    /** null for anything that is not a known order (unknown orders are ignored). */
    static Op parseOp(String text) {
        try {
            JSONObject o = new JSONObject(text);
            String op = o.optString("op", "");
            switch (op) {
                case "key":
                    return new Op(op, null, 0);
                case "stop":
                    return new Op(op, o.optString("reason", ""), 0);
                case "rate": {
                    int kbps = o.optInt("kbps", 0);
                    // sane limits: from a still picture to more than the HD default
                    return kbps >= 100 && kbps <= 20000 ? new Op(op, null, kbps) : null;
                }
                default:
                    return null;
            }
        } catch (JSONException e) {
            return null;
        }
    }

    /**
     * Clockwise rotation (0/90/180/270) that makes the picture upright: sensor orientation and the
     * screen rotation, like the Camera2 JPEG_ORIENTATION formula; the front camera is not mirrored.
     */
    static int rotation(int sensorOrientation, int displayDegrees, boolean front) {
        int d = ((displayDegrees % 360) + 360) % 360;
        int r = front ? (sensorOrientation + d) % 360 : (sensorOrientation - d + 360) % 360;
        return (r + 45) / 90 * 90 % 360;
    }

    /** ws:// address of the stream for an agent base URL ("http://host:port/"); null when unusable. */
    static String[] splitWs(String url) {
        if (url == null || !url.startsWith("ws://")) return null;
        String rest = url.substring(5);
        int slash = rest.indexOf('/');
        String hostPort = slash < 0 ? rest : rest.substring(0, slash);
        String path = slash < 0 ? "/" : rest.substring(slash);
        int colon = hostPort.lastIndexOf(':');
        String host = colon < 0 ? hostPort : hostPort.substring(0, colon);
        String port = colon < 0 ? "80" : hostPort.substring(colon + 1);
        if (host.isEmpty()) return null;
        try {
            int p = Integer.parseInt(port);
            if (p <= 0 || p > 65535) return null;
        } catch (NumberFormatException e) {
            return null;
        }
        return new String[] {host, port, path};
    }
}
