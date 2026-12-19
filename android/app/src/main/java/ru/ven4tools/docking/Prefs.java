package ru.ven4tools.docking;

import android.content.Context;
import android.content.SharedPreferences;

import java.security.SecureRandom;
import java.util.List;
import java.util.Map;
import java.util.UUID;

/**
 * Pairing data. MODE_PRIVATE: only this app can read the tokens; they never go into a URL.
 * 1.4: several PCs ({@link PcList}); baseUrl/token/wake… are those of the selected PC.
 */
final class Prefs {
    private static final String FILE = "docking";
    private final SharedPreferences p;
    private final PcList.Store store;
    private PcList list;
    /** false: the transfer of the 1.3 pairing could not be written yet (the old keys are still in use). */
    private boolean stored;

    Prefs(Context c) {
        p = c.getSharedPreferences(FILE, Context.MODE_PRIVATE);
        store = new PcList.Store() {
            @Override public String get(String key) { return p.contains(key) ? p.getString(key, null) : null; }

            @Override public boolean write(Map<String, String> put, List<String> remove) {
                SharedPreferences.Editor e = p.edit();
                for (Map.Entry<String, String> x : put.entrySet()) e.putString(x.getKey(), x.getValue());
                for (String k : remove) e.remove(k);
                return e.commit();
            }
        };
        PcList.Loaded l = PcList.load(store, Prefs::newId);
        list = l.list;
        stored = l.stored;
    }

    // Rendering depends on this device, not on the selected PC.
    boolean softwarePanel() { return p.getBoolean("softwarePanel", false); }
    void softwarePanel(boolean on) { p.edit().putBoolean("softwarePanel", on).apply(); }

    /** 8 random hex digits: the local number of a PC. */
    static String newId() {
        byte[] b = new byte[4];
        new SecureRandom().nextBytes(b);
        return Http.hex(b);
    }

    private void save() { stored = PcList.save(store, list, stored) || stored; }

    private PcList.Pc cur() { return list.active(); }

    // ---------- the list (1.4) ----------

    /** Copies of the PCs, in list order. */
    List<PcList.Pc> pcs() { return list.all(); }

    int pcCount() { return list.size(); }

    int pairedCount() { return list.pairedCount(); }

    String activeId() { return list.activeId(); }

    String activeName() { PcList.Pc c = cur(); return c == null ? "" : c.name; }

    boolean select(String id) {
        if (!list.select(id)) return false;
        save();
        return true;
    }

    /** Next / previous PC of the ring (dir > 0 / < 0); "" for an empty list. */
    String neighbour(int dir) { return list.neighbour(dir); }

    boolean rename(String id, String name) {
        if (!list.rename(id, name)) return false;
        save();
        return true;
    }

    boolean forget(String id) {
        if (!list.forget(id)) return false;
        save();
        return true;
    }

    /** The agent of the selected PC told its host name (the page passes state.host). */
    void hostName(String host) {
        if (list.hostName(list.activeId(), host)) save();
    }

    /** The list has no room for another PC. */
    boolean full() { return list.size() >= PcList.MAX; }

    // ---------- the selected PC (as in 1.0–1.3) ----------

    /** Agent base URL, e.g. "http://192.168.1.10:8765/" (no token, no path). */
    String baseUrl() { PcList.Pc c = cur(); return c == null ? "" : c.baseUrl; }

    String token() { PcList.Pc c = cur(); return c == null ? "" : c.token; }

    boolean paired() { return !baseUrl().isEmpty() && !token().isEmpty(); }

    /** A pairing succeeded: the PC is added (or the one with this address updated) and selected. false — the list is full. */
    boolean savePairing(String baseUrl, String token, String name) {
        if (list.add(baseUrl, token, name, Prefs::newId) == null) return false;
        save();
        return true;
    }

    boolean savePairing(String baseUrl, String token) { return savePairing(baseUrl, token, null); }

    /**
     * The editor gave an address without a token: the PC with this address is selected, or a new unpaired one is
     * added (the pairing screen then offers this address). Other PCs keep theirs.
     */
    void provisionAddress(String baseUrl) {
        PcList.Pc c = list.byOrigin(baseUrl);
        if (c != null) { list.select(c.id); save(); return; }
        if (list.add(baseUrl, "", null, Prefs::newId) != null) save();
    }

    /** The PC with this local id has moved (the search ran for it); false — it is gone or no longer there. */
    boolean moveTo(String id, String fromBase, String toBase) {
        PcList.Pc c = list.byId(id);
        if (c == null || !c.baseUrl.equals(fromBase) || list.byOrigin(toBase) != null) return false;
        c.baseUrl = toBase;
        save();
        return true;
    }

    void forgetToken() {
        PcList.Pc c = cur();
        if (c == null) return;
        c.token = "";
        save();
    }

    /** The PC with this id revoked the phone (see {@link PcList#revoke}); false — nothing changed. */
    boolean forgetToken(String id, String token) {
        if (!list.revoke(id, token)) return false;
        save();
        return true;
    }

    /** The PC address as the user typed it on the pairing screen; kept so an expired code is one tap to renew. */
    String typedAddress() { return p.getString("typedAddress", ""); }

    void saveTypedAddress(String s) { p.edit().putString("typedAddress", s == null ? "" : s.trim()).apply(); }

    /** PC's MAC for Wake on LAN ("AA:BB:CC:DD:EE:FF", from layout.wol), "" when unknown. */
    String wakeMac() { PcList.Pc c = cur(); return c == null ? "" : c.wakeMac; }

    String wakeBroadcast() { PcList.Pc c = cur(); return c == null ? "" : c.wakeBroadcast; }

    boolean canWake() { return WakeOnLan.parseMac(wakeMac()) != null; }

    /** Keeps a valid MAC (normalized) and the broadcast address of the selected PC; a malformed MAC changes nothing. */
    boolean saveWake(String mac, String broadcast) {
        String m = WakeOnLan.normalizeMac(mac);
        if (m == null) return false;
        String b = WakeOnLan.parseIpv4(broadcast) != null ? broadcast.trim() : "";
        PcList.Pc c = cur();
        if (c == null) return false;
        if (m.equals(c.wakeMac) && b.equals(c.wakeBroadcast)) return true;
        c.wakeMac = m;
        c.wakeBroadcast = b;
        save();
        return true;
    }

    /** Random id of this phone for /pair/start (not ANDROID_ID: nothing to track across apps). One for all PCs. */
    String deviceId() {
        String id = p.getString("deviceId", "");
        if (id.isEmpty()) {
            id = UUID.randomUUID().toString();
            p.edit().putString("deviceId", id).apply();
        }
        return id;
    }

    /**
     * "192.168.1.10", "192.168.1.10:8765", "http://host:port/anything" → "http://host:port/".
     * Returns null when the input is not a usable address.
     */
    static String normalizeBase(String in, int defaultPort) {
        if (in == null) return null;
        String s = in.trim();
        if (s.isEmpty()) return null;
        String scheme = "http://";
        if (s.startsWith("http://")) s = s.substring(7);
        else if (s.startsWith("https://")) { s = s.substring(8); scheme = "https://"; }
        int slash = s.indexOf('/');
        if (slash >= 0) s = s.substring(0, slash);
        int hash = s.indexOf('#');
        if (hash >= 0) s = s.substring(0, hash);
        if (s.isEmpty() || s.contains("@") || s.contains(" ")) return null;
        if (s.indexOf(':') < 0) s = s + ":" + defaultPort;
        int colon = s.lastIndexOf(':');
        try {
            int port = Integer.parseInt(s.substring(colon + 1));
            if (port <= 0 || port > 65535) return null;
        } catch (NumberFormatException e) {
            return null;
        }
        if (colon == 0) return null;
        return scheme + s + "/";
    }

    /** "http://host:port/" → "http://host:port" (origin as WebView reports it). */
    static String origin(String url) {
        if (url == null) return "";
        int start = url.indexOf("://");
        if (start < 0) return "";
        int end = url.indexOf('/', start + 3);
        String o = (end < 0 ? url : url.substring(0, end)).toLowerCase(java.util.Locale.ROOT);
        if (o.startsWith("http://") && o.endsWith(":80")) o = o.substring(0, o.length() - 3);
        if (o.startsWith("https://") && o.endsWith(":443")) o = o.substring(0, o.length() - 4);
        return o;
    }
}
