package ru.ven4tools.docking;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** 1.4 «Несколько ПК»: the list, the transfer of the 1.3 pairing, the ring. */
public class PcListTest {
    /** SharedPreferences stand-in; failWrites makes the next N writes fail (nothing written). */
    static final class FakeStore implements PcList.Store {
        final Map<String, String> m = new HashMap<>();
        int failWrites;
        int writes;

        @Override public String get(String key) { return m.get(key); }

        @Override public boolean write(Map<String, String> put, List<String> remove) {
            writes++;
            if (failWrites > 0) { failWrites--; return false; }
            m.putAll(put);
            for (String k : remove) m.remove(k);
            return true;
        }
    }

    /** Ids a, b, c, … */
    static PcList.Ids seq() {
        final int[] n = {0};
        return () -> String.valueOf((char) ('a' + n[0]++));
    }

    static FakeStore old13() {
        FakeStore s = new FakeStore();
        s.m.put("baseUrl", "http://192.168.1.10:8765/");
        s.m.put("token", "tok-home");
        s.m.put("wakeMac", "AA:BB:CC:DD:EE:FF");
        s.m.put("wakeBroadcast", "192.168.1.255");
        s.m.put("typedAddress", "192.168.1.10");
        s.m.put("deviceId", "dev-1");
        return s;
    }

    // ---------- transfer of the 1.3 pairing ----------

    @Test
    public void transferMovesTheOldPairingIntoTheList() {
        FakeStore s = old13();
        PcList.Loaded l = PcList.load(s, seq());
        assertTrue(l.stored);
        assertEquals(1, l.list.size());
        PcList.Pc p = l.list.active();
        assertEquals("http://192.168.1.10:8765/", p.baseUrl);
        assertEquals("tok-home", p.token);
        assertEquals("AA:BB:CC:DD:EE:FF", p.wakeMac);
        assertEquals("192.168.1.255", p.wakeBroadcast);
        assertEquals("192.168.1.10", p.name);
        // old keys gone, list written, deviceId and the typed address of the pairing screen kept
        for (String k : PcList.OLD_KEYS) assertNull(k, s.m.get(k));
        assertNotNull(s.m.get(PcList.KEY));
        assertEquals("dev-1", s.m.get("deviceId"));
        assertEquals("192.168.1.10", s.m.get("typedAddress"));
        // the next start reads the same list
        PcList again = PcList.load(s, seq()).list;
        assertEquals(p.id, again.activeId());
        assertEquals("tok-home", again.active().token);
    }

    @Test
    public void failedWriteKeepsTheOldKeysAndWorksAsBefore() {
        FakeStore s = old13();
        s.failWrites = 1;
        PcList.Loaded l = PcList.load(s, seq());
        assertFalse(l.stored);
        assertNull(s.m.get(PcList.KEY));
        assertEquals("tok-home", s.m.get("token"));
        assertEquals("http://192.168.1.10:8765/", s.m.get("baseUrl"));
        // the launcher still has the PC in memory
        assertEquals("tok-home", l.list.active().token);
    }

    @Test
    public void transferIsRepeatedOnTheNextStart() {
        FakeStore s = old13();
        s.failWrites = 1;
        assertFalse(PcList.load(s, seq()).stored);
        PcList.Loaded l = PcList.load(s, seq());
        assertTrue(l.stored);
        assertEquals("tok-home", l.list.active().token);
        for (String k : PcList.OLD_KEYS) assertNull(s.m.get(k));
    }

    @Test
    public void oldKeysLeftByAFailedRemovalAreRemovedNextTime() {
        FakeStore s = old13();
        // the list is written, the removal of the old keys fails
        PcList.Store flaky = new PcList.Store() {
            int n;
            @Override public String get(String key) { return s.get(key); }
            @Override public boolean write(Map<String, String> put, List<String> remove) {
                if (++n == 2) return false;
                return s.write(put, remove);
            }
        };
        assertTrue(PcList.load(flaky, seq()).stored);
        assertEquals("tok-home", s.m.get("token"));
        PcList.Loaded l = PcList.load(s, seq());
        assertTrue(l.stored);
        assertEquals(1, l.list.size());
        for (String k : PcList.OLD_KEYS) assertNull(s.m.get(k));
    }

    @Test
    public void saveAfterAFailedTransferWritesTheListAndRemovesOldKeys() {
        FakeStore s = old13();
        s.failWrites = 1;
        PcList.Loaded l = PcList.load(s, seq());
        l.list.add("http://10.0.0.5:8765/", "tok-mini", "MINI", seq());
        assertTrue(PcList.save(s, l.list, l.stored));
        assertNull(s.m.get("token"));
        assertEquals(2, PcList.parse(s.m.get(PcList.KEY)).size());
    }

    @Test
    public void saveThatFailsAgainKeepsTheSelectedPcInTheOldKeys() {
        FakeStore s = old13();
        s.failWrites = 1;
        PcList.Loaded l = PcList.load(s, seq());
        l.list.add("http://10.0.0.5:8765/", "tok-mini", "MINI", seq());
        s.failWrites = 1;
        assertFalse(PcList.save(s, l.list, false));
        assertEquals("tok-mini", s.m.get("token"));
        assertEquals("http://10.0.0.5:8765/", s.m.get("baseUrl"));
    }

    @Test
    public void nothingToTransferGivesAnEmptyList() {
        FakeStore s = new FakeStore();
        PcList.Loaded l = PcList.load(s, seq());
        assertTrue(l.list.isEmpty());
        assertNull(l.list.active());
        assertEquals("", l.list.activeId());
        assertEquals(0, s.writes);
    }

    @Test
    public void garbageListFallsBackToTheOldPairing() {
        FakeStore s = old13();
        s.m.put(PcList.KEY, "{not json");
        PcList.Loaded l = PcList.load(s, seq());
        assertEquals("tok-home", l.list.active().token);
    }

    // ---------- add / update / forget ----------

    @Test
    public void addingANewPcSelectsIt() {
        PcList l = new PcList();
        PcList.Ids ids = seq();
        l.add("http://192.168.1.10:8765/", "t1", "HOME", ids);
        PcList.Pc mini = l.add("http://10.0.0.5:8765/", "t2", "MINI", ids);
        assertEquals(2, l.size());
        assertEquals(mini.id, l.activeId());
        assertEquals("MINI", l.active().name);
    }

    @Test
    public void theSamePcAgainUpdatesWithoutADuplicate() {
        PcList l = new PcList();
        PcList.Ids ids = seq();
        PcList.Pc home = l.add("http://192.168.1.10:8765/", "t1", "HOME", ids);
        home.wakeMac = "AA:BB:CC:DD:EE:FF";
        l.add("http://10.0.0.5:8765/", "t2", "MINI", ids);
        PcList.Pc again = l.add("http://192.168.1.10:8765", "t1-new", null, ids);
        assertEquals(2, l.size());
        assertEquals(home.id, again.id);
        assertEquals("t1-new", again.token);
        assertEquals("HOME", again.name);
        assertEquals("AA:BB:CC:DD:EE:FF", again.wakeMac);
        assertEquals(home.id, l.activeId());
    }

    @Test
    public void addingByAddressNamesThePcByItsAddress() {
        PcList l = new PcList();
        assertEquals("10.0.0.5", l.add("http://10.0.0.5:8765/", "t", null, seq()).name);
    }

    @Test
    public void limitIsEight() {
        PcList l = new PcList();
        PcList.Ids ids = seq();
        for (int i = 0; i < PcList.MAX; i++) assertNotNull(l.add("http://10.0.0." + (i + 1) + ":8765/", "t" + i, null, ids));
        assertNull(l.add("http://10.0.0.99:8765/", "t", null, ids));
        assertEquals(PcList.MAX, l.size());
        // a PC already in the list is still updated when the list is full
        assertNotNull(l.add("http://10.0.0.3:8765/", "fresh", null, ids));
        assertEquals("fresh", l.active().token);
    }

    @Test
    public void forgettingTheSelectedPcSelectsTheNext() {
        PcList l = new PcList();
        PcList.Ids ids = seq();
        PcList.Pc a = l.add("http://10.0.0.1:8765/", "ta", null, ids);
        PcList.Pc b = l.add("http://10.0.0.2:8765/", "tb", null, ids);
        PcList.Pc c = l.add("http://10.0.0.3:8765/", "tc", null, ids);
        l.select(b.id);
        assertTrue(l.forget(b.id));
        assertEquals(c.id, l.activeId());
        assertNull(l.byId(b.id));
        assertTrue(l.forget(c.id));
        assertEquals(a.id, l.activeId());
        assertTrue(l.forget(a.id));
        assertTrue(l.isEmpty());
        assertFalse(l.forget(a.id));
    }

    @Test
    public void forgettingAnotherPcKeepsTheSelection() {
        PcList l = new PcList();
        PcList.Ids ids = seq();
        PcList.Pc a = l.add("http://10.0.0.1:8765/", "ta", null, ids);
        PcList.Pc b = l.add("http://10.0.0.2:8765/", "tb", null, ids);
        l.forget(a.id);
        assertEquals(b.id, l.activeId());
    }

    @Test
    public void aLateRevokeTouchesOnlyThePcItWasSentTo() {
        PcList l = new PcList();
        PcList.Ids ids = seq();
        PcList.Pc a = l.add("http://10.0.0.1:8765/", "ta", null, ids);
        PcList.Pc b = l.add("http://10.0.0.2:8765/", "tb", null, ids);
        // the report went to A, the person switched to B before the 401 came back
        assertTrue(l.revoke(a.id, "ta"));
        assertEquals("", l.byId(a.id).token);
        assertEquals("tb", l.byId(b.id).token);
        assertEquals(b.id, l.activeId());
        // A was paired again since: the old token's 401 changes nothing
        l.add("http://10.0.0.1:8765/", "ta2", null, ids);
        assertFalse(l.revoke(a.id, "ta"));
        assertEquals("ta2", l.byId(a.id).token);
        // forgotten PC, empty token
        assertFalse(l.revoke("zz", "ta2"));
        assertFalse(l.revoke(b.id, ""));
    }

    @Test
    public void renameSticksAndTheHostNameNoLongerReplacesIt() {
        PcList l = new PcList();
        PcList.Pc p = l.add("http://10.0.0.1:8765/", "t", null, seq());
        assertTrue(l.hostName(p.id, "LAB-PC"));
        assertEquals("LAB-PC", l.active().name);
        assertTrue(l.rename(p.id, "  Мини-ПК  "));
        assertEquals("Мини-ПК", l.active().name);
        assertFalse(l.hostName(p.id, "LAB-PC"));
        assertFalse(l.rename(p.id, "   "));
        assertEquals("Мини-ПК", l.active().name);
        // a new pairing of the same PC keeps the typed name
        l.add("http://10.0.0.1:8765/", "t2", "LAB-PC", seq());
        assertEquals("Мини-ПК", l.active().name);
    }

    @Test
    public void jsonRoundTrip() {
        PcList l = new PcList();
        PcList.Ids ids = seq();
        PcList.Pc a = l.add("http://10.0.0.1:8765/", "ta", "HOME", ids);
        a.wakeMac = "AA:BB:CC:DD:EE:FF";
        a.wakeBroadcast = "10.0.0.255";
        l.add("http://10.0.0.2:8765/", "tb", "MINI", ids);
        l.rename(a.id, "Дом");
        l.select(a.id);
        PcList back = PcList.parse(l.toJson());
        assertEquals(2, back.size());
        assertEquals(a.id, back.activeId());
        PcList.Pc x = back.active();
        assertEquals("Дом", x.name);
        assertTrue(x.customName);
        assertEquals("ta", x.token);
        assertEquals("AA:BB:CC:DD:EE:FF", x.wakeMac);
        assertEquals("10.0.0.255", x.wakeBroadcast);
    }

    @Test
    public void parseDropsDuplicatesAndAnUnknownSelection() {
        String json = "{\"active\":\"zz\",\"pcs\":[{\"id\":\"a\",\"baseUrl\":\"http://1.1.1.1:8765/\",\"token\":\"t\"},"
                + "{\"id\":\"a\",\"baseUrl\":\"http://2.2.2.2:8765/\"},{\"baseUrl\":\"no id\"},5]}";
        PcList l = PcList.parse(json);
        assertEquals(1, l.size());
        assertEquals("a", l.activeId());
        assertNull(PcList.parse(""));
        assertNull(PcList.parse(null));
    }

    // ---------- the ring ----------

    @Test
    public void nextAndPreviousGoRound() {
        PcList l = new PcList();
        PcList.Ids ids = seq();
        PcList.Pc a = l.add("http://10.0.0.1:8765/", "ta", null, ids);
        PcList.Pc b = l.add("http://10.0.0.2:8765/", "tb", null, ids);
        PcList.Pc c = l.add("http://10.0.0.3:8765/", "tc", null, ids);
        l.select(a.id);
        assertEquals(b.id, l.neighbour(1));
        assertEquals(c.id, l.neighbour(-1));
        l.select(c.id);
        assertEquals(a.id, l.neighbour(1));
        assertEquals(b.id, l.neighbour(-1));
    }

    @Test
    public void ringOfOneAndOfNone() {
        PcList l = new PcList();
        assertEquals("", l.neighbour(1));
        PcList.Pc a = l.add("http://10.0.0.1:8765/", "ta", null, seq());
        assertEquals(a.id, l.neighbour(1));
        assertEquals(a.id, l.neighbour(-1));
    }

    @Test
    public void repeatingIdGeneratorStillGivesUniqueIds() {
        PcList l = new PcList();
        PcList.Ids same = () -> "x";
        PcList.Pc a = l.add("http://10.0.0.1:8765/", "ta", null, same);
        PcList.Pc b = l.add("http://10.0.0.2:8765/", "tb", null, same);
        assertFalse(a.id.equals(b.id));
    }

    @Test
    public void shortAddress() {
        assertEquals("192.168.1.10", PcList.shortAddr("http://192.168.1.10:8765/"));
        assertEquals("pc.local", PcList.shortAddr("https://pc.local/"));
        assertEquals("", PcList.shortAddr(null));
    }
}
