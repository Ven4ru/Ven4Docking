package ru.ven4tools.docking;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/** 1.4: the USB match code goes to every paired PC with its own token; only its maker says 200. */
public class UsbProbeTest {
    private static final String NONCE = "0123456789abcdef0123456789ABCDEF";

    private static PcList.Pc pc(String id, String base, String token) {
        PcList.Pc p = new PcList.Pc();
        p.id = id;
        p.baseUrl = base;
        p.token = token;
        return p;
    }

    @Test
    public void nonceIs32Hex() {
        assertTrue(UsbProbe.validNonce(NONCE));
        assertFalse(UsbProbe.validNonce(null));
        assertFalse(UsbProbe.validNonce(""));
        assertFalse(UsbProbe.validNonce(NONCE + "0"));
        assertFalse(UsbProbe.validNonce("0123456789abcdef0123456789abcdeg"));
        assertFalse(UsbProbe.validNonce("0123456789abcdef0123456789abcd\"}"));
    }

    @Test
    public void bodyIsLowerCaseJson() {
        assertEquals("{\"nonce\":\"0123456789abcdef0123456789abcdef\"}", UsbProbe.body(NONCE));
    }

    @Test
    public void targetsArePairedPcsSelectedFirst() {
        List<PcList.Pc> pcs = new ArrayList<>();
        pcs.add(pc("home", "http://192.168.1.10:8765/", "t-home"));
        pcs.add(pc("old", "http://192.168.1.11:8765/", ""));
        pcs.add(pc("mini", "http://10.0.0.5:8765/", "t-mini"));
        List<PcList.Pc> t = UsbProbe.targets(pcs, "mini");
        assertEquals(2, t.size());
        assertEquals("mini", t.get(0).id);
        assertEquals("home", t.get(1).id);
    }

    @Test
    public void everyPcGetsTheCodeWithItsOwnTokenAndOnlyItsMakerAccepts() {
        List<PcList.Pc> pcs = new ArrayList<>();
        pcs.add(pc("home", "http://192.168.1.10:8765/", "t-home"));
        pcs.add(pc("mini", "http://10.0.0.5:8765/", "t-mini"));
        final Map<String, String> asked = new ConcurrentHashMap<>();
        String got = UsbProbe.send(pcs, NONCE, (url, token, json) -> {
            asked.put(url, token + " " + json);
            return url.startsWith("http://10.0.0.5:8765/") ? 200 : 404;
        });
        assertEquals("mini", got);
        assertEquals("t-mini {\"nonce\":\"0123456789abcdef0123456789abcdef\"}", asked.get("http://10.0.0.5:8765/api/v1/monitor/probe"));
        // the home PC may or may not have been asked before the answer came; if so — with its own token
        String home = asked.get("http://192.168.1.10:8765/api/v1/monitor/probe");
        if (home != null) assertTrue(home.startsWith("t-home "));
    }

    @Test
    public void noPcAcceptsOrAllAreAway() {
        List<PcList.Pc> pcs = Collections.singletonList(pc("home", "http://192.168.1.10:8765/", "t"));
        assertNull(UsbProbe.send(pcs, NONCE, (u, t, j) -> 404));
        assertNull(UsbProbe.send(pcs, NONCE, (u, t, j) -> { throw new java.io.IOException("away"); }));
        assertNull(UsbProbe.send(Collections.<PcList.Pc>emptyList(), NONCE, (u, t, j) -> 200));
        assertNull(UsbProbe.send(pcs, "bad", (u, t, j) -> 200));
    }
}
