package ru.ven4tools.docking;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.EOFException;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.List;

/** 1.4 «Монитор»: the video channel's messages, the control lines, the area, Annex-B, the wait rules. */
public class MonitorProtoTest {
    private static byte[] utf8(String s) { return s.getBytes(StandardCharsets.UTF_8); }

    private static DataInputStream stream(byte[]... parts) throws IOException {
        ByteArrayOutputStream o = new ByteArrayOutputStream();
        for (byte[] p : parts) o.write(p);
        return new DataInputStream(new ByteArrayInputStream(o.toByteArray()));
    }

    private static byte[] frameData(long us, byte[] annexB) {
        byte[] d = new byte[8 + annexB.length];
        for (int i = 0; i < 8; i++) d[i] = (byte) (us >>> (56 - 8 * i));
        System.arraycopy(annexB, 0, d, 8, annexB.length);
        return d;
    }

    // ---------- video messages ----------

    @Test
    public void headerFrameAndStateInOrder() throws IOException {
        byte[] au = {0, 0, 0, 1, 0x65, 1, 2, 3};
        DataInputStream in = stream(
                MonitorProto.message(MonitorProto.T_HEADER, utf8("{\"v\":1,\"codec\":\"h264\",\"w\":1600,\"h\":720}")),
                MonitorProto.message(MonitorProto.T_FRAME, frameData(0x0102030405060708L, au)),
                MonitorProto.message(MonitorProto.T_STATE, utf8("{\"locked\":true}")));
        MonitorProto.Message m = MonitorProto.read(in);
        assertEquals(MonitorProto.T_HEADER, m.type);
        MonitorProto.Header h = MonitorProto.header(m.data);
        assertEquals(1600, h.w);
        assertEquals(720, h.h);

        m = MonitorProto.read(in);
        assertEquals(MonitorProto.T_FRAME, m.type);
        MonitorProto.Frame f = MonitorProto.frame(m.data);
        assertEquals(0x0102030405060708L, f.captureUs);
        assertEquals(au.length, f.length);
        byte[] got = new byte[f.length];
        System.arraycopy(f.data, f.offset, got, 0, f.length);
        assertArrayEquals(au, got);

        m = MonitorProto.read(in);
        assertEquals(MonitorProto.T_STATE, m.type);
        assertTrue(MonitorProto.locked(m.data));
        assertNull(MonitorProto.read(in)); // clean end between messages
    }

    @Test
    public void lengthIsBigEndian() {
        byte[] m = MonitorProto.message(2, new byte[0x0102]);
        assertEquals(2, m[0]);
        assertEquals(0, m[1]);
        assertEquals(0, m[2]);
        assertEquals(1, m[3]);
        assertEquals(2, m[4]);
    }

    @Test
    public void frameOverTwoMegabytesBreaks() throws IOException {
        byte[] head = {MonitorProto.T_FRAME, 0, 0x20, 0, 0x09}; // 2 MB + 9 > 2 MB + 8 time bytes
        try {
            MonitorProto.read(stream(head));
            fail();
        } catch (MonitorProto.ProtocolException expected) {
            // ok
        }
        // exactly 2 MB of picture + 8 bytes of time is allowed
        byte[] max = MonitorProto.message(MonitorProto.T_FRAME, new byte[MonitorProto.MAX_FRAME + 8]);
        assertEquals(MonitorProto.MAX_FRAME + 8, MonitorProto.read(stream(max)).data.length);
    }

    @Test
    public void bigTextMessageBreaks() throws IOException {
        byte[] head = {MonitorProto.T_HEADER, 0, 1, 0, 1};
        try {
            MonitorProto.read(stream(head));
            fail();
        } catch (MonitorProto.ProtocolException expected) {
            // ok
        }
    }

    @Test
    public void negativeLengthBreaks() throws IOException {
        try {
            MonitorProto.read(stream(new byte[]{MonitorProto.T_FRAME, (byte) 0x80, 0, 0, 0}));
            fail();
        } catch (MonitorProto.ProtocolException expected) {
            // ok
        }
    }

    @Test
    public void truncatedMessagesAreErrors() throws IOException {
        try {
            MonitorProto.read(stream(new byte[]{MonitorProto.T_FRAME, 0, 0}));
            fail();
        } catch (MonitorProto.ProtocolException expected) {
            // ok
        }
        try {
            MonitorProto.read(stream(new byte[]{MonitorProto.T_FRAME, 0, 0, 0, 20, 1, 2, 3}));
            fail();
        } catch (EOFException expected) {
            // ok
        }
    }

    @Test
    public void unknownTypeIsReadAndCanBeSkipped() throws IOException {
        DataInputStream in = stream(MonitorProto.message(9, utf8("later")),
                MonitorProto.message(MonitorProto.T_STATE, utf8("{\"locked\":false}")));
        assertEquals(9, MonitorProto.read(in).type);
        MonitorProto.Message m = MonitorProto.read(in);
        assertFalse(MonitorProto.locked(m.data));
    }

    @Test
    public void wrongHeadersAreRejected() {
        String[] bad = {
            "{\"v\":2,\"codec\":\"h264\",\"w\":1600,\"h\":720}",
            "{\"v\":1,\"codec\":\"hevc\",\"w\":1600,\"h\":720}",
            "{\"v\":1,\"codec\":\"h264\",\"w\":0,\"h\":720}",
            "{\"v\":1,\"codec\":\"h264\",\"w\":1600,\"h\":99999}",
            "not json",
        };
        for (String b : bad) {
            try {
                MonitorProto.header(utf8(b));
                fail(b);
            } catch (MonitorProto.ProtocolException expected) {
                // ok
            }
        }
    }

    @Test
    public void frameWithoutTimeIsRejected() {
        try {
            MonitorProto.frame(new byte[7]);
            fail();
        } catch (MonitorProto.ProtocolException expected) {
            // ok
        }
    }

    @Test
    public void lockedGarbageIsUnlocked() {
        assertFalse(MonitorProto.locked(utf8("{")));
        assertFalse(MonitorProto.locked(utf8("{}")));
    }

    // ---------- control lines ----------

    @Test
    public void phoneLines() {
        assertEquals("hello 1600 720 320 0123456789abcdef0123456789abcdef\n",
                MonitorProto.hello(1600, 720, 320, "0123456789abcdef0123456789abcdef"));
        assertEquals("video 0123456789abcdef0123456789abcdef\n", MonitorProto.videoProof("0123456789abcdef0123456789abcdef"));
        assertEquals("d 0 0.50000 0.25000 1234\n", MonitorProto.touch('d', 0, 0.5f, 0.25f, 1234));
        assertEquals("m 3 1.00000 0.00000 5\n", MonitorProto.touch('m', 3, 1.7f, -0.2f, 5));
        assertEquals("u 1 0.00000 0.00000 9\n", MonitorProto.touch('u', 1, Float.NaN, 0f, 9));
        assertEquals("key\n", MonitorProto.KEY);
        assertEquals("exit\n", MonitorProto.EXIT);
    }

    @Test
    public void decimalPointIsAlwaysADot() {
        java.util.Locale was = java.util.Locale.getDefault();
        try {
            java.util.Locale.setDefault(new java.util.Locale("ru", "RU"));
            assertEquals("d 0 0.12346 0.50000 1\n", MonitorProto.touch('d', 0, 0.123456f, 0.5f, 1));
        } finally {
            java.util.Locale.setDefault(was);
        }
    }

    @Test
    public void pcLines() {
        MonitorProto.Command c = MonitorProto.parse("bye cable\n");
        assertEquals(MonitorProto.Command.BYE, c.kind);
        assertEquals("cable", c.arg);
        assertEquals(MonitorProto.Command.BYE, MonitorProto.parse("bye").kind);
        assertEquals(MonitorProto.Command.DEBUG, MonitorProto.parse("debug 1").kind);
        assertEquals("0", MonitorProto.parse("debug 0").arg);
        assertEquals(MonitorProto.Command.UNKNOWN, MonitorProto.parse("byebye").kind);
        assertEquals(MonitorProto.Command.UNKNOWN, MonitorProto.parse("").kind);
        assertEquals(MonitorProto.Command.UNKNOWN, MonitorProto.parse(null).kind);
        StringBuilder longLine = new StringBuilder("bye ");
        for (int i = 0; i < 300; i++) longLine.append('x');
        assertEquals(MonitorProto.Command.UNKNOWN, MonitorProto.parse(longLine.toString()).kind);
    }

    // ---------- the key of a session (1.4.1) ----------

    private static final String P = "0123456789abcdef0123456789abcdef", A = "FEDCBA9876543210FEDCBA9876543210";

    @Test
    public void keyFromTheIntent() {
        MonitorProto.Key k = MonitorProto.key(P + A);
        assertEquals(P, k.phone);
        assertEquals(A.toLowerCase(java.util.Locale.ROOT), k.agent);
        // an agent of 1.4.0 passes nothing; garbage is no key
        assertNull(MonitorProto.key(null));
        assertNull(MonitorProto.key(""));
        assertNull(MonitorProto.key(P));
        assertNull(MonitorProto.key(P + A.substring(1) + "g"));
    }

    @Test
    public void authLineOfThisSessionOnly() {
        MonitorProto.Key k = MonitorProto.key(P + A);
        assertTrue(MonitorProto.authOk("auth " + A.toLowerCase(java.util.Locale.ROOT), k));
        assertTrue(MonitorProto.authOk("auth " + A + "\r", k));
        assertFalse(MonitorProto.authOk("auth " + P, k));
        assertFalse(MonitorProto.authOk("auth", k));
        assertFalse(MonitorProto.authOk("d 0 0.5 0.5 1", k));
        assertFalse(MonitorProto.authOk(null, k));
        assertFalse(MonitorProto.authOk("auth " + A, null));
    }

    @Test
    public void lineBeforeTheBinaryStreamIsReadExactly() throws IOException {
        byte[] head = ("auth " + A + "\n").getBytes(StandardCharsets.US_ASCII);
        byte[] msg = MonitorProto.message(MonitorProto.T_HEADER, "{\"v\":1,\"codec\":\"h264\",\"w\":8,\"h\":8}".getBytes(StandardCharsets.UTF_8));
        byte[] all = new byte[head.length + msg.length];
        System.arraycopy(head, 0, all, 0, head.length);
        System.arraycopy(msg, 0, all, head.length, msg.length);
        java.io.ByteArrayInputStream in = new java.io.ByteArrayInputStream(all);
        assertEquals("auth " + A, MonitorProto.readLine(in));
        // nothing of the stream was read ahead
        MonitorProto.Message m = MonitorProto.read(new java.io.DataInputStream(in));
        assertEquals(MonitorProto.T_HEADER, m.type);
        // endless garbage without a line end, or an empty stream: no line
        StringBuilder junk = new StringBuilder();
        for (int i = 0; i < 400; i++) junk.append('x');
        assertNull(MonitorProto.readLine(new java.io.ByteArrayInputStream(junk.toString().getBytes(StandardCharsets.US_ASCII))));
        assertNull(MonitorProto.readLine(new java.io.ByteArrayInputStream(new byte[0])));
    }

    // ---------- area without the cut-out ----------

    @Test
    public void areaWithoutTheCutOut() {
        // 1600×720 landscape, camera notch on the left (80 px)
        MonitorArea.Rect a = MonitorArea.area(1600, 720, 80, 0, 0, 0);
        assertEquals(80, a.x);
        assertEquals(0, a.y);
        assertEquals(1520, a.w);
        assertEquals(720, a.h);
        // no cut-out: the whole window
        MonitorArea.Rect full = MonitorArea.area(1600, 720, 0, 0, 0, 0);
        assertEquals(1600, full.w);
        // negative insets are ignored, too large ones give an empty area
        assertEquals(1600, MonitorArea.area(1600, 720, -5, 0, 0, 0).w);
        assertTrue(MonitorArea.area(100, 100, 60, 0, 60, 0).empty());
    }

    @Test
    public void pictureIsOneToOneAndCentred() {
        MonitorArea.Rect a = MonitorArea.area(1600, 720, 0, 0, 0, 0);
        // the agent rounds 1600 → 1600, 720 → 720: fills the area
        MonitorArea.Rect p = MonitorArea.picture(a, 1600, 720);
        assertEquals(0, p.x);
        assertEquals(1600, p.w);
        // 1544×720 (realme C11 without the notch in the 08.12 test): bars of 28 px on each side
        p = MonitorArea.picture(a, 1544, 720);
        assertEquals(28, p.x);
        assertEquals(0, p.y);
        assertEquals(1544, p.w);
        assertEquals(720, p.h);
        // with the notch on the left: the picture is centred in the area, not the window
        MonitorArea.Rect n = MonitorArea.area(1600, 720, 56, 0, 0, 0);
        p = MonitorArea.picture(n, MonitorArea.roundW(n.w), MonitorArea.roundH(n.h));
        assertEquals(1544, p.w);
        assertEquals(56, p.x);
    }

    @Test
    public void tooBigPictureIsScaledDownKeepingTheAspect() {
        MonitorArea.Rect a = MonitorArea.area(1600, 720, 0, 0, 0, 0);
        MonitorArea.Rect p = MonitorArea.picture(a, 1920, 1080);
        assertEquals(720, p.h);
        assertEquals(1280, p.w);
        assertEquals(160, p.x);
    }

    @Test
    public void noVideoYetMeansTheWholeArea() {
        MonitorArea.Rect a = MonitorArea.area(1600, 720, 40, 0, 0, 0);
        MonitorArea.Rect p = MonitorArea.picture(a, 0, 0);
        assertEquals(a.x, p.x);
        assertEquals(a.w, p.w);
    }

    @Test
    public void touchesAreFractionsOfThePicture() {
        MonitorArea.Rect p = new MonitorArea.Rect(28, 0, 1544, 720);
        assertEquals(0f, MonitorArea.fx(p, 28), 1e-6);
        assertEquals(0.5f, MonitorArea.fx(p, 28 + 772), 1e-6);
        assertEquals(1f, MonitorArea.fx(p, 1572), 1e-6);
        // on the black bar: held at the edge
        assertEquals(0f, MonitorArea.fx(p, 5), 1e-6);
        assertEquals(1f, MonitorArea.fx(p, 1599), 1e-6);
        assertEquals(0.25f, MonitorArea.fy(p, 180), 1e-6);
    }

    @Test
    public void roundingAsTheAgentDoes() {
        assertEquals(1544, MonitorArea.roundW(1551));
        assertEquals(720, MonitorArea.roundH(721));
    }

    // ---------- Annex-B ----------

    @Test
    public void spsPpsAreTakenOutOfAKeyFrame() {
        byte[] f = {0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1f, 0, 0, 0, 1, 0x68, (byte) 0xce, 0x3c, (byte) 0x80,
                0, 0, 1, 0x06, 0x05, 0, 0, 0, 1, 0x65, (byte) 0x88, (byte) 0x84, 0x00};
        List<AnnexB.Nal> n = AnnexB.split(f, 0, f.length);
        assertEquals(4, n.size());
        assertEquals(AnnexB.SPS, n.get(0).type);
        assertEquals(AnnexB.PPS, n.get(1).type);
        assertEquals(6, n.get(2).type);
        assertEquals(AnnexB.IDR, n.get(3).type);
        assertArrayEquals(new byte[]{0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1f}, AnnexB.find(f, n, AnnexB.SPS));
        assertArrayEquals(new byte[]{0, 0, 0, 1, 0x68, (byte) 0xce, 0x3c, (byte) 0x80}, AnnexB.find(f, n, AnnexB.PPS));
        // the trailing zero of the last NAL is not part of it
        assertArrayEquals(new byte[]{0, 0, 0, 1, 0x06, 0x05, 0, 0, 0, 1, 0x65, (byte) 0x88, (byte) 0x84},
                AnnexB.withoutParams(f, n));
        assertTrue(AnnexB.has(n, AnnexB.IDR));
    }

    @Test
    public void pFrameHasNoParams() {
        byte[] f = {0, 0, 1, 0x41, (byte) 0x9a, 0x10};
        List<AnnexB.Nal> n = AnnexB.split(f, 0, f.length);
        assertEquals(1, n.size());
        assertEquals(AnnexB.SLICE, n.get(0).type);
        assertNull(AnnexB.find(f, n, AnnexB.SPS));
        assertFalse(AnnexB.has(n, AnnexB.IDR));
    }

    @Test
    public void splitRespectsOffsetAndGarbage() {
        byte[] f = {9, 9, 9, 0, 0, 1, 0x41, 0x01, 0, 0, 1};
        List<AnnexB.Nal> n = AnnexB.split(f, 3, f.length - 3);
        assertEquals(1, n.size());
        assertEquals(6, n.get(0).start);
        assertTrue(AnnexB.split(new byte[]{1, 2, 3}, 0, 3).isEmpty());
    }

    // ---------- when the screen gives up ----------

    @Test
    public void noPcWithinThreeSecondsCloses() {
        assertNull(MonitorRules.check(2999, 1, 0, 0, 0));
        assertEquals("no_video", MonitorRules.check(3001, 1, 0, 0, 0));
    }

    @Test
    public void driverReloadTimeIsAllowedAfterHello() {
        // connected at 1 s, hello at 1.3 s, the driver reloads for 10 s: still waiting
        assertNull(MonitorRules.check(11_300, 1, 1000, 1300, 0));
        assertEquals("no_video", MonitorRules.check(16_300, 1, 1000, 1300, 0));
    }

    @Test
    public void afterTheHeaderSilenceIsFine() {
        assertNull(MonitorRules.check(600_000, 1, 1000, 1300, 2000));
    }

    @Test
    public void connectedWithoutAnAreaGivesUpToo() {
        assertNull(MonitorRules.check(10_000, 1, 1000, 0, 0));
        assertEquals("no_video", MonitorRules.check(19_000, 1, 1000, 0, 0));
    }
}
