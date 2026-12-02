package ru.ven4tools.docking;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import java.util.Arrays;
import java.util.Collections;

public class CameraBridgeTest {
    @Test
    public void startFromTheAgentAnswer() throws Exception {
        CameraBridge.Start s = CameraBridge.parseStart("{\"start\":\"Zx81-qq\",\"quality\":\"480p15\",\"camera\":\"back\"}");
        assertEquals("Zx81-qq", s.start);
        assertEquals("480p15", s.quality);
        assertEquals("back", s.camera);
        CameraBridge.Start d = CameraBridge.parseStart("{\"start\":\"n1\",\"quality\":\"8k\",\"camera\":null}");
        assertEquals("720p30", d.quality);
        assertEquals("front", d.camera);
        assertEquals("1", CameraBridge.parseStart("{\"start\":\"n\",\"camera\":\"1\"}").camera);
    }

    @Test
    public void badStartsAreRefused() throws Exception {
        assertNull(CameraBridge.parseStart(null));
        assertNull(CameraBridge.parseStart("not json"));
        assertNull(CameraBridge.parseStart("{}"));
        assertNull(CameraBridge.parseStart("{\"start\":\"\"}"));
        assertNull(CameraBridge.parseStart("{\"start\":\"a b\"}"));
        assertNull(CameraBridge.parseStart("{\"start\":\"" + new String(new char[200]).replace('\0', 'x') + "\"}"));
        assertEquals("front", CameraBridge.parseStart("{\"start\":\"n\",\"camera\":\"../x y\"}").camera);
    }

    @Test
    public void streamAddressOfThePairedAgent() throws Exception {
        assertEquals("ws://192.168.1.10:8765/api/v1/camera", CameraBridge.wsUrl("http://192.168.1.10:8765/"));
        assertEquals("ws://10.0.2.2:18765/api/v1/camera", CameraBridge.wsUrl("http://10.0.2.2:18765"));
        assertNull(CameraBridge.wsUrl("https://pc:8765/"));
        assertNull(CameraBridge.wsUrl(""));
        assertNull(CameraBridge.wsUrl(null));
        assertNull(CameraBridge.wsUrl("http:///"));
    }

    @Test
    public void moduleJson() throws Exception {
        JSONObject o = new JSONObject(CameraBridge.module(true, "1.3.0", true,
                Arrays.asList(new CameraBridge.Cam("0", "back"), new CameraBridge.Cam("1", "front"))));
        assertTrue(o.getBoolean("installed"));
        assertEquals("1.3.0", o.getString("version"));
        assertTrue(o.getBoolean("permission"));
        JSONArray c = o.getJSONArray("cameras");
        assertEquals(2, c.length());
        assertEquals("front", c.getJSONObject(1).getString("facing"));
        assertEquals("1", c.getJSONObject(1).getString("id"));

        JSONObject none = new JSONObject(CameraBridge.module(false, "x", true, Collections.singletonList(new CameraBridge.Cam("0", "back"))));
        assertFalse(none.getBoolean("installed"));
        assertTrue(none.isNull("version"));
        assertFalse(none.getBoolean("permission"));
        assertEquals(0, none.getJSONArray("cameras").length());
    }

    @Test
    public void stateJson() throws Exception {
        JSONObject on = new JSONObject(CameraBridge.state("on", null, 29));
        assertEquals("on", on.getString("state"));
        assertEquals(29, on.getInt("fps"));
        assertFalse(on.has("error"));
        JSONObject err = new JSONObject(CameraBridge.state("error", "на ПК уже работает другая камера", 0));
        assertEquals("на ПК уже работает другая камера", err.getString("error"));
        assertFalse(err.has("fps"));
        assertEquals("{\"state\":\"off\"}", CameraBridge.state("off", "", 0));
    }
}
