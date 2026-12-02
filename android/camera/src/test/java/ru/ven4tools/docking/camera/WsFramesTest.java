package ru.ven4tools.docking.camera;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.junit.Assert.fail;

import org.junit.Test;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

public class WsFramesTest {
    private static final byte[] MASK = {(byte) 0x37, (byte) 0xfa, (byte) 0x21, (byte) 0x3d};

    @Test
    public void rfcMaskedHello() {
        // RFC 6455, 5.7: a single-frame masked text message "Hello"
        byte[] f = WsFrames.frame(WsFrames.OP_TEXT, "Hello".getBytes(StandardCharsets.US_ASCII), MASK);
        assertArrayEquals(new byte[] {(byte) 0x81, (byte) 0x85, 0x37, (byte) 0xfa, 0x21, 0x3d, 0x7f, (byte) 0x9f, 0x4d, 0x51, 0x58}, f);
    }

    @Test
    public void lengthForms() {
        byte[] h7 = WsFrames.header(WsFrames.OP_BINARY, 125, MASK);
        assertEquals(6, h7.length);
        assertEquals((byte) 0x82, h7[0]);
        assertEquals((byte) (0x80 | 125), h7[1]);

        byte[] h16 = WsFrames.header(WsFrames.OP_BINARY, 126, MASK);
        assertEquals(8, h16.length);
        assertEquals((byte) (0x80 | 126), h16[1]);
        assertEquals(0, h16[2]);
        assertEquals(126, h16[3]);
        byte[] h16max = WsFrames.header(WsFrames.OP_BINARY, 65535, MASK);
        assertEquals(8, h16max.length);
        assertEquals((byte) 0xff, h16max[2]);
        assertEquals((byte) 0xff, h16max[3]);

        byte[] h64 = WsFrames.header(WsFrames.OP_BINARY, 65536, MASK);
        assertEquals(14, h64.length);
        assertEquals((byte) (0x80 | 127), h64[1]);
        assertArrayEquals(new byte[] {0, 0, 0, 0, 0, 1, 0, 0}, java.util.Arrays.copyOfRange(h64, 2, 10));
        assertArrayEquals(MASK, java.util.Arrays.copyOfRange(h64, 10, 14));
    }

    @Test
    public void maskInPiecesEqualsMaskAtOnce() {
        byte[] a = new byte[1000], b = new byte[1000];
        for (int i = 0; i < a.length; i++) a[i] = b[i] = (byte) (i * 7);
        WsFrames.mask(a, 0, a.length, MASK, 0);
        WsFrames.mask(b, 0, 333, MASK, 0);
        WsFrames.mask(b, 333, 667, MASK, 333);
        assertArrayEquals(a, b);
        WsFrames.mask(a, 0, a.length, MASK, 0);
        assertEquals((byte) 7, a[1]);
    }

    @Test
    public void readsOwnFramesBack() throws IOException {
        for (int len : new int[] {0, 5, 125, 126, 65535, 65536, 200_000}) {
            byte[] p = new byte[len];
            for (int i = 0; i < len; i++) p[i] = (byte) i;
            byte[] f = WsFrames.frame(WsFrames.OP_BINARY, p.clone(), MASK);
            WsFrames.Frame r = WsFrames.read(new ByteArrayInputStream(f), 1 << 20);
            assertTrue(r.fin);
            assertEquals(WsFrames.OP_BINARY, r.opcode);
            assertArrayEquals("len " + len, p, r.payload);
        }
    }

    @Test
    public void readsUnmaskedServerFrames() throws IOException {
        // server → client: not masked; 16-bit length
        byte[] payload = new byte[300];
        byte[] f = new byte[4 + 300];
        f[0] = (byte) 0x81;
        f[1] = 126;
        f[2] = 1;
        f[3] = 44;
        WsFrames.Frame r = WsFrames.read(new ByteArrayInputStream(f), 1000);
        assertEquals(WsFrames.OP_TEXT, r.opcode);
        assertArrayEquals(payload, r.payload);
        // ping with a body, then a close with code 1000
        WsFrames.Frame ping = WsFrames.read(new ByteArrayInputStream(new byte[] {(byte) 0x89, 2, 'h', 'i'}), 1000);
        assertEquals(WsFrames.OP_PING, ping.opcode);
        assertEquals("hi", new String(ping.payload, StandardCharsets.US_ASCII));
    }

    @Test
    public void rejectsBadFrames() {
        expectFail(new byte[] {(byte) 0x82, 127, 0, 0, 0, 0, 0, 0x10, 0, 1}, 1 << 20); // 1 MB + 1 byte: over the limit
        expectFail(new byte[] {(byte) 0x89, 126, 0, (byte) 200}, 1 << 20);              // control frame over 125
        expectFail(new byte[] {(byte) 0xC2, 0}, 1 << 20);                               // reserved bit
        expectFail(new byte[] {(byte) 0x82, 5, 1, 2}, 1 << 20);                         // cut short
    }

    private static void expectFail(byte[] b, int max) {
        try {
            WsFrames.read(new ByteArrayInputStream(b), max);
            fail("accepted a bad frame");
        } catch (IOException expected) {
            // ok
        }
    }

    @Test
    public void handshake() throws IOException {
        // RFC 6455, 1.3
        assertEquals("s3pPLMBiTxaQ9kYGzzhZRbK+xOo=", WsFrames.accept("dGhlIHNhbXBsZSBub25jZQ=="));
        String req = WsFrames.request("192.168.1.10", 8765, "/api/v1/camera", "k", "TOKEN");
        assertTrue(req.startsWith("GET /api/v1/camera HTTP/1.1\r\n"));
        assertTrue(req.contains("\r\nAuthorization: Bearer TOKEN\r\n"));
        assertTrue(req.contains("\r\nSec-WebSocket-Version: 13\r\n"));
        assertTrue(req.endsWith("\r\n\r\n"));
        assertFalse(req.contains("?"));
        String head = WsFrames.readHead(new ByteArrayInputStream(
                "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nSEC-WEBSOCKET-ACCEPT: abc\r\n\r\n\u0081\u0000".getBytes(StandardCharsets.ISO_8859_1)));
        assertEquals(101, WsFrames.status(head));
        assertEquals("abc", WsFrames.headerValue(head, "Sec-WebSocket-Accept"));
        assertNull(WsFrames.headerValue(head, "X-None"));
        assertEquals(409, WsFrames.status("HTTP/1.1 409 Conflict\r\n\r\n"));
        assertEquals(-1, WsFrames.status("garbage"));
    }

    @Test
    public void base64() {
        assertEquals("", WsFrames.base64(new byte[0]));
        assertEquals("Zg==", WsFrames.base64("f".getBytes(StandardCharsets.US_ASCII)));
        assertEquals("Zm8=", WsFrames.base64("fo".getBytes(StandardCharsets.US_ASCII)));
        assertEquals("Zm9v", WsFrames.base64("foo".getBytes(StandardCharsets.US_ASCII)));
        assertEquals("Zm9vYmFy", WsFrames.base64("foobar".getBytes(StandardCharsets.US_ASCII)));
        assertEquals("/+8=", WsFrames.base64(new byte[] {(byte) 0xff, (byte) 0xef}));
    }

    @Test
    public void closePayload() {
        byte[] p = WsFrames.closePayload(1000, "ok");
        assertArrayEquals(new byte[] {0x03, (byte) 0xe8, 'o', 'k'}, p);
        assertEquals(125, WsFrames.closePayload(1001, new String(new char[300]).replace('\0', 'x')).length);
    }
}
