package ru.ven4tools.docking.camera;

import java.io.ByteArrayOutputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;

/**
 * WebSocket (RFC 6455) framing for the client side, without Android APIs (JVM-tested).
 * Client frames are always masked; server frames are read masked or not.
 */
final class WsFrames {
    static final int OP_CONT = 0x0, OP_TEXT = 0x1, OP_BINARY = 0x2, OP_CLOSE = 0x8, OP_PING = 0x9, OP_PONG = 0xA;
    private static final String GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

    private WsFrames() { }

    /** One frame from the server. */
    static final class Frame {
        final boolean fin;
        final int opcode;
        final byte[] payload;

        Frame(boolean fin, int opcode, byte[] payload) {
            this.fin = fin;
            this.opcode = opcode;
            this.payload = payload;
        }
    }

    /** Header of a final, masked frame: 2 bytes + 0/2/8 bytes of length (7/16/64-bit form) + 4 bytes of mask. */
    static byte[] header(int opcode, long len, byte[] mask) {
        if (mask == null || mask.length != 4) throw new IllegalArgumentException("mask");
        if (len < 0) throw new IllegalArgumentException("len");
        int extra = len < 126 ? 0 : len <= 0xFFFF ? 2 : 8;
        byte[] h = new byte[2 + extra + 4];
        h[0] = (byte) (0x80 | (opcode & 0x0F));
        if (extra == 0) {
            h[1] = (byte) (0x80 | len);
        } else if (extra == 2) {
            h[1] = (byte) (0x80 | 126);
            h[2] = (byte) (len >>> 8);
            h[3] = (byte) len;
        } else {
            h[1] = (byte) (0x80 | 127);
            for (int i = 0; i < 8; i++) h[2 + i] = (byte) (len >>> (56 - 8 * i));
        }
        System.arraycopy(mask, 0, h, 2 + extra, 4);
        return h;
    }

    /**
     * XORs buf[off, off+len) with the mask in place; pos is the index of buf[off] in the whole payload
     * (a payload may be masked in several pieces).
     */
    static void mask(byte[] buf, int off, int len, byte[] mask, long pos) {
        for (int i = 0; i < len; i++) buf[off + i] ^= mask[(int) ((pos + i) & 3)];
    }

    /** A whole masked frame (control frames, text, tests). */
    static byte[] frame(int opcode, byte[] payload, byte[] mask) {
        byte[] h = header(opcode, payload.length, mask);
        byte[] out = new byte[h.length + payload.length];
        System.arraycopy(h, 0, out, 0, h.length);
        System.arraycopy(payload, 0, out, h.length, payload.length);
        mask(out, h.length, payload.length, mask, 0);
        return out;
    }

    /** Reads one frame; a payload over maxLen (or a control frame over 125 bytes) is a protocol error. */
    static Frame read(InputStream in, int maxLen) throws IOException {
        int b0 = readByte(in), b1 = readByte(in);
        if ((b0 & 0x70) != 0) throw new IOException("reserved bits");
        boolean fin = (b0 & 0x80) != 0;
        int opcode = b0 & 0x0F;
        boolean masked = (b1 & 0x80) != 0;
        long len = b1 & 0x7F;
        if (len == 126) {
            len = ((long) readByte(in) << 8) | readByte(in);
        } else if (len == 127) {
            len = 0;
            for (int i = 0; i < 8; i++) len = (len << 8) | readByte(in);
            if (len < 0) throw new IOException("length");
        }
        if (opcode >= 0x8 && (len > 125 || !fin)) throw new IOException("control frame");
        if (len > maxLen) throw new IOException("frame too big: " + len);
        byte[] m = null;
        if (masked) {
            m = new byte[4];
            readFully(in, m, 0, 4);
        }
        byte[] payload = new byte[(int) len];
        readFully(in, payload, 0, payload.length);
        if (m != null) mask(payload, 0, payload.length, m, 0);
        return new Frame(fin, opcode, payload);
    }

    /** Close payload: 2-byte code + UTF-8 reason. */
    static byte[] closePayload(int code, String reason) {
        byte[] r = reason == null ? new byte[0] : reason.getBytes(StandardCharsets.UTF_8);
        int n = Math.min(r.length, 123);
        byte[] p = new byte[2 + n];
        p[0] = (byte) (code >>> 8);
        p[1] = (byte) code;
        System.arraycopy(r, 0, p, 2, n);
        return p;
    }

    /** Handshake request (the token goes into Authorization, never into the URL). */
    static String request(String host, int port, String path, String key, String token) {
        StringBuilder sb = new StringBuilder();
        sb.append("GET ").append(path).append(" HTTP/1.1\r\n")
                .append("Host: ").append(host).append(':').append(port).append("\r\n")
                .append("Upgrade: websocket\r\n")
                .append("Connection: Upgrade\r\n")
                .append("Sec-WebSocket-Key: ").append(key).append("\r\n")
                .append("Sec-WebSocket-Version: 13\r\n");
        if (token != null && !token.isEmpty()) sb.append("Authorization: Bearer ").append(token).append("\r\n");
        sb.append("User-Agent: Ven4Docking-camera\r\n\r\n");
        return sb.toString();
    }

    /** Expected Sec-WebSocket-Accept for a key. */
    static String accept(String key) {
        try {
            MessageDigest sha1 = MessageDigest.getInstance("SHA-1");
            return base64(sha1.digest((key + GUID).getBytes(StandardCharsets.US_ASCII)));
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException(e);
        }
    }

    /** Status code of "HTTP/1.1 101 Switching Protocols"; -1 when unreadable. */
    static int status(String head) {
        if (head == null) return -1;
        int a = head.indexOf(' ');
        if (a < 0 || a + 4 > head.length()) return -1;
        try {
            return Integer.parseInt(head.substring(a + 1, a + 4));
        } catch (NumberFormatException e) {
            return -1;
        }
    }

    /** Value of a header in a response head (case-insensitive name), null when absent. */
    static String headerValue(String head, String name) {
        String want = name.toLowerCase(java.util.Locale.ROOT) + ":";
        for (String line : head.split("\r\n")) {
            if (line.toLowerCase(java.util.Locale.ROOT).startsWith(want)) return line.substring(want.length()).trim();
        }
        return null;
    }

    /** Reads a response head up to the empty line (at most 8 KB). */
    static String readHead(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        int state = 0;
        while (state < 4) {
            int c = in.read();
            if (c < 0) throw new EOFException("handshake");
            out.write(c);
            if (out.size() > 8192) throw new IOException("handshake head too long");
            state = (c == '\r' && (state == 0 || state == 2)) ? state + 1 : (c == '\n' && (state == 1 || state == 3)) ? state + 1 : (c == '\r' ? 1 : 0);
        }
        return out.toString("ISO-8859-1");
    }

    private static final char[] B64 = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".toCharArray();

    /** Standard Base64 with padding (java.util.Base64 is API 26+, android.util.Base64 is not on the JVM). */
    static String base64(byte[] b) {
        StringBuilder sb = new StringBuilder((b.length + 2) / 3 * 4);
        for (int i = 0; i < b.length; i += 3) {
            int n = (b[i] & 0xFF) << 16;
            if (i + 1 < b.length) n |= (b[i + 1] & 0xFF) << 8;
            if (i + 2 < b.length) n |= b[i + 2] & 0xFF;
            sb.append(B64[(n >>> 18) & 63]).append(B64[(n >>> 12) & 63]);
            sb.append(i + 1 < b.length ? B64[(n >>> 6) & 63] : '=');
            sb.append(i + 2 < b.length ? B64[n & 63] : '=');
        }
        return sb.toString();
    }

    private static int readByte(InputStream in) throws IOException {
        int c = in.read();
        if (c < 0) throw new EOFException();
        return c;
    }

    private static void readFully(InputStream in, byte[] b, int off, int len) throws IOException {
        while (len > 0) {
            int n = in.read(b, off, len);
            if (n < 0) throw new EOFException();
            off += n;
            len -= n;
        }
    }
}
