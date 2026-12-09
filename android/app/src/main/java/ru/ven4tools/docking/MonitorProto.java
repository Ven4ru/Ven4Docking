package ru.ven4tools.docking;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.DataInputStream;
import java.io.EOFException;
import java.io.IOException;
import java.io.InputStream;
import java.util.Locale;

/**
 * 1.4 «Монитор»: the two channels between the agent and {@link MonitorActivity} over `adb forward`
 * (spec «Монитор» 6.3). Pure Java: parsed and built here, tested on the JVM.
 *
 * Video, PC → phone (phone port 27183): message = 1 byte type, 4 bytes length (big-endian), data.
 *   1 header {"v":1,"codec":"h264","w":W,"h":H}; 2 frame: 8 bytes capture time (µs, BE) + H.264 Annex-B of one frame;
 *   3 state {"locked":bool}. A frame over 2 MB breaks the connection.
 * Control, ASCII lines (phone port 27184): phone → PC `hello w h dpi P` first, `d|m|u id x y ms`, `key`, `exit`;
 *   PC → phone `auth A` first, then `bye <reason>` (and, proposed by J, `debug 0|1`).
 *
 * 1.4.1, a key per session (spec «Монитор» 10): the agent passes `--es key <P><A>` (32 hex digits each) in `am start`;
 * any app on the phone could open these local ports. The phone shows P first (in `hello`, and as `video P` — the
 * first line of the video channel), the PC answers `auth A`; touches go and video is read only on a proven connection.
 */
final class MonitorProto {
    static final int VIDEO_PORT = 27183, CONTROL_PORT = 27184;
    static final int T_HEADER = 1, T_FRAME = 2, T_STATE = 3;
    /** A frame larger than this breaks the connection. */
    static final int MAX_FRAME = 2 << 20;
    /** Header and state are small JSON texts. */
    static final int MAX_TEXT = 64 << 10;
    static final int MAX_LINE = 256;
    /** Touch ids beyond the PC's synthetic device (10 contacts) are not sent. */
    static final int MAX_CONTACTS = 10;

    private MonitorProto() { }

    /** A broken stream (too big, wrong header): the channel is closed. */
    static final class ProtocolException extends IOException {
        ProtocolException(String m) { super(m); }
    }

    static final class Message {
        final int type;
        final byte[] data;
        Message(int type, byte[] data) { this.type = type; this.data = data; }
    }

    static final class Header {
        final int w, h;
        Header(int w, int h) { this.w = w; this.h = h; }
    }

    static final class Frame {
        final long captureUs;
        /** Annex-B of the frame: data[offset, offset+length). */
        final byte[] data;
        final int offset, length;
        Frame(long captureUs, byte[] data, int offset, int length) {
            this.captureUs = captureUs; this.data = data; this.offset = offset; this.length = length;
        }
    }

    // ---------- video ----------

    /** Reads one message; null at a clean end of the stream (between messages). */
    static Message read(DataInputStream in) throws IOException {
        int type = in.read();
        if (type < 0) return null;
        int len;
        try {
            len = in.readInt();
        } catch (EOFException e) {
            throw new ProtocolException("обрыв в заголовке сообщения");
        }
        if (len < 0) throw new ProtocolException("длина < 0");
        int max = type == T_FRAME ? MAX_FRAME + 8 : MAX_TEXT;
        if (len > max) throw new ProtocolException("сообщение " + len + " байт больше " + max);
        byte[] data = new byte[len];
        in.readFully(data);
        return new Message(type, data);
    }

    static Message read(InputStream in) throws IOException {
        return read(in instanceof DataInputStream ? (DataInputStream) in : new DataInputStream(in));
    }

    /** Header of the stream; ProtocolException for another version, codec or a wrong size. */
    static Header header(byte[] data) throws ProtocolException {
        try {
            JSONObject o = new JSONObject(new String(data, "UTF-8"));
            if (o.optInt("v", 0) != 1) throw new ProtocolException("версия потока " + o.opt("v"));
            if (!"h264".equals(o.optString("codec"))) throw new ProtocolException("кодек " + o.optString("codec"));
            int w = o.optInt("w", 0), h = o.optInt("h", 0);
            if (w <= 0 || h <= 0 || w > 8192 || h > 8192) throw new ProtocolException("размер " + w + "x" + h);
            return new Header(w, h);
        } catch (JSONException | java.io.UnsupportedEncodingException e) {
            throw new ProtocolException("заголовок не JSON");
        }
    }

    static Frame frame(byte[] data) throws ProtocolException {
        if (data.length < 8) throw new ProtocolException("кадр без времени");
        if (data.length - 8 > MAX_FRAME) throw new ProtocolException("кадр больше 2 МБ");
        long t = 0;
        for (int i = 0; i < 8; i++) t = (t << 8) | (data[i] & 0xff);
        return new Frame(t, data, 8, data.length - 8);
    }

    /** {"locked":bool}; garbage → not locked. */
    static boolean locked(byte[] data) {
        try {
            return new JSONObject(new String(data, "UTF-8")).optBoolean("locked", false);
        } catch (Exception e) {
            return false;
        }
    }

    /** Builds a message (tests and a local check). */
    static byte[] message(int type, byte[] data) {
        byte[] out = new byte[5 + data.length];
        out[0] = (byte) type;
        out[1] = (byte) (data.length >>> 24);
        out[2] = (byte) (data.length >>> 16);
        out[3] = (byte) (data.length >>> 8);
        out[4] = (byte) data.length;
        System.arraycopy(data, 0, out, 5, data.length);
        return out;
    }

    // ---------- control ----------

    static String hello(int w, int h, int dpi, String proof) { return "hello " + w + " " + h + " " + dpi + " " + proof + "\n"; }

    /** The phone's first line on the video channel. */
    static String videoProof(String proof) { return "video " + proof + "\n"; }

    /** The key of a session: what the phone shows and what the PC must show. */
    static final class Key {
        final String phone, agent;
        Key(String phone, String agent) { this.phone = phone; this.agent = agent; }
    }

    /** The `key` extra (64 hex digits) → the key; null when missing or malformed (an agent of 1.4.0). */
    static Key key(String extra) {
        if (extra == null || extra.length() != 64) return null;
        for (int i = 0; i < 64; i++) if (Character.digit(extra.charAt(i), 16) < 0) return null;
        String k = extra.toLowerCase(Locale.ROOT);
        return new Key(k.substring(0, 32), k.substring(32));
    }

    /** The PC's `auth A` line shows this session's key. */
    static boolean authOk(String line, Key key) {
        if (line == null || key == null) return false;
        String s = line.trim();
        if (!s.startsWith("auth ")) return false;
        String a = s.substring(5).trim().toLowerCase(Locale.ROOT);
        if (a.length() != key.agent.length()) return false;
        int diff = 0;
        for (int i = 0; i < a.length(); i++) diff |= a.charAt(i) ^ key.agent.charAt(i);
        return diff == 0;
    }

    /**
     * One line of at most {@link #MAX_LINE} bytes, read byte by byte (the video channel goes on in binary right after
     * it, nothing may be read ahead). Without the `\n`; null at the end of the stream or for a longer line.
     */
    static String readLine(InputStream in) throws IOException {
        StringBuilder b = new StringBuilder();
        while (b.length() <= MAX_LINE) {
            int c = in.read();
            if (c < 0) return null;
            if (c == '\n') return b.toString();
            b.append((char) c);
        }
        return null;
    }

    /** kind: 'd', 'm' or 'u'; x, y — fractions of the picture, clamped to 0..1; ms — phone time. */
    static String touch(char kind, int id, float x, float y, long ms) {
        return String.format(Locale.US, "%c %d %.5f %.5f %d\n", kind, id, clamp01(x), clamp01(y), ms);
    }

    static final String KEY = "key\n", EXIT = "exit\n";

    /** A line from the PC. */
    static final class Command {
        static final int UNKNOWN = 0, BYE = 1, DEBUG = 2;
        final int kind;
        final String arg;
        Command(int kind, String arg) { this.kind = kind; this.arg = arg; }
    }

    static Command parse(String line) {
        if (line == null) return new Command(Command.UNKNOWN, "");
        String s = line.trim();
        if (s.length() > MAX_LINE) return new Command(Command.UNKNOWN, "");
        if (s.equals("bye")) return new Command(Command.BYE, "");
        if (s.startsWith("bye ")) return new Command(Command.BYE, s.substring(4).trim());
        if (s.equals("debug 1")) return new Command(Command.DEBUG, "1");
        if (s.equals("debug 0")) return new Command(Command.DEBUG, "0");
        return new Command(Command.UNKNOWN, s);
    }

    static float clamp01(float v) {
        if (Float.isNaN(v)) return 0f;
        return v < 0f ? 0f : v > 1f ? 1f : v;
    }
}
