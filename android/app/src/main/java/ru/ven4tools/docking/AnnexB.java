package ru.ven4tools.docking;

import java.io.ByteArrayOutputStream;
import java.util.ArrayList;
import java.util.List;

/**
 * H.264 Annex-B of one frame (1.4 «Монитор»): NAL units, SPS/PPS for the decoder set-up and the access unit without
 * them (the path proven in the 08.12 test: SPS/PPS go into csd-0/csd-1, the decoder gets the rest).
 */
final class AnnexB {
    static final int SPS = 7, PPS = 8, IDR = 5, SLICE = 1;

    private AnnexB() { }

    /** One NAL unit: data[start, end) without the start code; type = data[start] & 0x1f. */
    static final class Nal {
        final int start, end, type;
        Nal(int start, int end, int type) { this.start = start; this.end = end; this.type = type; }
    }

    /** NAL units of data[off, off+len) split on 00 00 01 / 00 00 00 01. */
    static List<Nal> split(byte[] b, int off, int len) {
        List<Nal> out = new ArrayList<>();
        int end = off + len;
        int i = startCode(b, off, end);
        while (i >= 0) {
            int payload = i + 3;
            int next = startCode(b, payload, end);
            int nalEnd = next < 0 ? end : next;
            // a 4-byte start code of the next NAL (and trailing zeros) do not belong to this one
            while (nalEnd > payload && b[nalEnd - 1] == 0) nalEnd--;
            if (nalEnd > payload) out.add(new Nal(payload, nalEnd, b[payload] & 0x1f));
            i = next;
        }
        return out;
    }

    static int startCode(byte[] b, int from, int end) {
        for (int i = Math.max(0, from); i + 2 < end; i++) {
            if (b[i] == 0 && b[i + 1] == 0 && b[i + 2] == 1) return i;
        }
        return -1;
    }

    /** The NAL of this type with a 4-byte start code (csd-0 / csd-1), null when the frame has none. */
    static byte[] find(byte[] b, List<Nal> nals, int type) {
        for (Nal n : nals) {
            if (n.type != type) continue;
            byte[] r = new byte[4 + n.end - n.start];
            r[3] = 1;
            System.arraycopy(b, n.start, r, 4, n.end - n.start);
            return r;
        }
        return null;
    }

    static boolean has(List<Nal> nals, int type) {
        for (Nal n : nals) if (n.type == type) return true;
        return false;
    }

    /** The frame without SPS/PPS (each NAL with a 4-byte start code). */
    static byte[] withoutParams(byte[] b, List<Nal> nals) {
        ByteArrayOutputStream o = new ByteArrayOutputStream();
        for (Nal n : nals) {
            if (n.type == SPS || n.type == PPS) continue;
            o.write(0); o.write(0); o.write(0); o.write(1);
            o.write(b, n.start, n.end - n.start);
        }
        return o.toByteArray();
    }
}
