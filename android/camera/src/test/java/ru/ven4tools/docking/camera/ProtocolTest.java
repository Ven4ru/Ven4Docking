package ru.ven4tools.docking.camera;

import static org.junit.Assert.assertArrayEquals;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertSame;
import static org.junit.Assert.assertTrue;

import org.json.JSONObject;
import org.junit.Test;

public class ProtocolTest {
    @Test
    public void helloIsTheContractMessage() throws Exception {
        JSONObject o = new JSONObject(Protocol.hello("A1b2\"x", Protocol.HD, "1", 270));
        assertEquals(1, o.getInt("v"));
        assertEquals("A1b2\"x", o.getString("start"));
        assertEquals("h264", o.getString("codec"));
        assertEquals(1280, o.getInt("w"));
        assertEquals(720, o.getInt("h"));
        assertEquals(30, o.getInt("fps"));
        assertEquals("1", o.getString("camera"));
        assertEquals(270, o.getInt("rotation"));
        assertEquals(8, o.length());
    }

    @Test
    public void frameHeader() throws Exception {
        byte[] h = Protocol.header(true, 0x0102030405060708L);
        assertArrayEquals(new byte[] {1, 1, 2, 3, 4, 5, 6, 7, 8}, h);
        assertEquals(0, Protocol.header(false, 0)[0]);
        byte[] big = Protocol.header(false, 1_000_000_000_000L);
        long t = 0;
        for (int i = 1; i < 9; i++) t = (t << 8) | (big[i] & 0xFF);
        assertEquals(1_000_000_000_000L, t);
    }

    @Test
    public void configGoesOnlyInFrontOfKeyFrames() throws Exception {
        byte[] sps = {0, 0, 0, 1, 0x67, 1, 0, 0, 0, 1, 0x68, 2};
        byte[] idr = {0, 0, 0, 1, 0x65, 9, 9};
        byte[] key = Protocol.packet(true, 5, sps, idr, 0, idr.length);
        assertEquals(9 + sps.length + idr.length, key.length);
        assertEquals(1, key[0]);
        assertEquals(5, key[8]);
        assertTrue(Protocol.annexB(key, 9, key.length - 9));
        assertEquals(0x67, key[13]);
        assertEquals(0x65, key[9 + sps.length + 4]);

        byte[] p = {0, 0, 1, 0x41, 7};
        byte[] delta = Protocol.packet(false, 6, sps, p, 0, p.length);
        assertEquals(9 + p.length, delta.length);
        assertEquals(0, delta[0]);
        assertEquals(0x41, delta[12]);
        assertTrue(Protocol.annexB(delta, 9, p.length));
        assertFalse(Protocol.annexB(new byte[] {0, 1, 1}, 0, 3));
        // no config yet: a key frame goes as it is
        assertEquals(9 + idr.length, Protocol.packet(true, 0, null, idr, 0, idr.length).length);
    }

    @Test
    public void cleanStarts() throws Exception {
        // IDR (type 5)
        assertTrue(Protocol.startsClean(new byte[] {0, 0, 0, 1, 0x65, (byte) 0x88, 0}, 0, 7));
        // non-IDR slice: first_mb 0 (bit 1), slice_type 7 = I (ue 0001000) → 1 0001000 → 0x88
        assertTrue(Protocol.startsClean(new byte[] {0, 0, 0, 1, 0x41, (byte) 0x88, 0}, 0, 7));
        // slice_type 5 = P (ue 00110) → 1 00110 xx → 0x98
        assertFalse(Protocol.startsClean(new byte[] {0, 0, 0, 1, 0x41, (byte) 0x98, 0}, 0, 7));
        // slice_type 0 = P (ue 1) → 1 1 → 0xC0
        assertFalse(Protocol.startsClean(new byte[] {0, 0, 1, 0x41, (byte) 0xC0}, 0, 5));
        // SPS/PPS first, then the IDR
        assertTrue(Protocol.startsClean(new byte[] {0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 0, 0, 1, 0x65, 1}, 0, 18));
        // a second slice of an I picture (first_mb != 0) is not a start
        assertFalse(Protocol.startsClean(new byte[] {0, 0, 1, 0x41, 0x44, 0}, 0, 6));
        assertFalse(Protocol.startsClean(new byte[] {1, 2, 3}, 0, 3));
    }

    @Test
    public void modes() throws Exception {
        assertSame(Protocol.HD, Protocol.pick("720p30", true, true));
        assertSame(Protocol.HD, Protocol.pick(null, true, true));
        assertSame(Protocol.SD, Protocol.pick("720p30", false, true));
        assertSame(Protocol.SD, Protocol.pick("480p15", true, true));
        assertNull(Protocol.pick("720p30", false, false));
        assertNull(Protocol.pick("480p15", true, false));
        assertEquals(2500, Protocol.HD.kbps);
        assertEquals(15, Protocol.SD.fps);
    }

    @Test
    public void ordersOfTheAgent() throws Exception {
        assertEquals("key", Protocol.parseOp("{\"op\":\"key\"}").op);
        Protocol.Op stop = Protocol.parseOp("{\"op\":\"stop\",\"reason\":\"нет потребителя 60 с\"}");
        assertEquals("stop", stop.op);
        assertEquals("нет потребителя 60 с", stop.reason);
        assertEquals("", Protocol.parseOp("{\"op\":\"stop\"}").reason);
        assertEquals(1200, Protocol.parseOp("{\"op\":\"rate\",\"kbps\":1200}").kbps);
        assertNull(Protocol.parseOp("{\"op\":\"rate\",\"kbps\":5}"));
        assertNull(Protocol.parseOp("{\"op\":\"record\"}"));
        assertNull(Protocol.parseOp("not json"));
        assertNull(Protocol.parseOp("[]"));
    }

    @Test
    public void rotation() throws Exception {
        // a typical back camera (90°) on a phone turned to landscape (90°) is upright
        assertEquals(0, Protocol.rotation(90, 90, false));
        assertEquals(90, Protocol.rotation(90, 0, false));
        assertEquals(180, Protocol.rotation(90, 270, false));
        // a typical front camera (270°)
        assertEquals(0, Protocol.rotation(270, 90, true));
        assertEquals(270, Protocol.rotation(270, 0, true));
        assertEquals(180, Protocol.rotation(270, 270, true));
    }

    @Test
    public void wsAddress() throws Exception {
        assertArrayEquals(new String[] {"10.0.2.2", "18765", "/api/v1/camera"}, Protocol.splitWs("ws://10.0.2.2:18765/api/v1/camera"));
        assertArrayEquals(new String[] {"pc", "80", "/"}, Protocol.splitWs("ws://pc"));
        assertNull(Protocol.splitWs("wss://pc/x"));
        assertNull(Protocol.splitWs("ws://:80/x"));
        assertNull(Protocol.splitWs("ws://pc:99999/x"));
        assertNull(Protocol.splitWs(null));
    }

    @Test
    public void refusals() throws Exception {
        assertEquals("на ПК уже работает другая камера", CameraService.refusal(409));
        assertEquals("ПК не принял токен телефона", CameraService.refusal(401));
        assertEquals("ПК отказал (500)", CameraService.refusal(500));
    }
}
