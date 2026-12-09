package ru.ven4tools.docking;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * 1.4 «Несколько ПК»: the PCs this phone is paired with (up to {@link #MAX}) and the selected one.
 * Pure Java (org.json only): the storage is behind {@link Store}, so the transfer of the old single pairing
 * and every operation are tested on the JVM. Spec 2026-12-08-ven4docking-1.4-multi-pc-design.md, sections 2–4.
 */
final class PcList {
    static final int MAX = 8;
    /** SharedPreferences key of the list (JSON). */
    static final String KEY = "pcs";
    /** Keys of the single pairing of 1.0–1.3.x; removed after the list is written. */
    static final List<String> OLD_KEYS = Collections.unmodifiableList(Arrays.asList("baseUrl", "token", "wakeMac", "wakeBroadcast"));

    /** Key-value storage with an all-or-nothing write (SharedPreferences.Editor.commit()). */
    interface Store {
        String get(String key);

        /** Puts and removes in one write; false — nothing was written. */
        boolean write(Map<String, String> put, List<String> remove);
    }

    /** Random local id of a PC (only on this phone). */
    interface Ids { String next(); }

    static final class Pc {
        String id = "", name = "", baseUrl = "", token = "", typedAddress = "", wakeMac = "", wakeBroadcast = "";
        /** The name was typed by the person: the agent's host name no longer replaces it. */
        boolean customName;

        boolean paired() { return !baseUrl.isEmpty() && !token.isEmpty(); }

        Pc copy() {
            Pc p = new Pc();
            p.id = id; p.name = name; p.baseUrl = baseUrl; p.token = token; p.typedAddress = typedAddress;
            p.wakeMac = wakeMac; p.wakeBroadcast = wakeBroadcast; p.customName = customName;
            return p;
        }

        JSONObject json() throws JSONException {
            JSONObject o = new JSONObject();
            o.put("id", id).put("name", name).put("baseUrl", baseUrl).put("token", token).put("typedAddress", typedAddress)
                    .put("wakeMac", wakeMac).put("wakeBroadcast", wakeBroadcast).put("customName", customName);
            return o;
        }

        static Pc of(JSONObject o) {
            Pc p = new Pc();
            p.id = o.optString("id", "");
            p.name = o.optString("name", "");
            p.baseUrl = o.optString("baseUrl", "");
            p.token = o.optString("token", "");
            p.typedAddress = o.optString("typedAddress", "");
            p.wakeMac = o.optString("wakeMac", "");
            p.wakeBroadcast = o.optString("wakeBroadcast", "");
            p.customName = o.optBoolean("customName", false);
            return p;
        }
    }

    private final List<Pc> pcs = new ArrayList<>();
    private String active = "";

    // ---------- reading ----------

    int size() { return pcs.size(); }

    boolean isEmpty() { return pcs.isEmpty(); }

    /** Copies, in list order. */
    List<Pc> all() {
        List<Pc> out = new ArrayList<>();
        for (Pc p : pcs) out.add(p.copy());
        return out;
    }

    /** The selected PC (the first one when the saved choice is gone), null for an empty list. */
    Pc active() {
        Pc p = byId(active);
        if (p == null && !pcs.isEmpty()) p = pcs.get(0);
        return p;
    }

    String activeId() { Pc p = active(); return p == null ? "" : p.id; }

    Pc byId(String id) {
        if (id == null || id.isEmpty()) return null;
        for (Pc p : pcs) if (p.id.equals(id)) return p;
        return null;
    }

    Pc byOrigin(String baseUrl) {
        String o = Prefs.origin(baseUrl);
        if (o.isEmpty()) return null;
        for (Pc p : pcs) if (Prefs.origin(p.baseUrl).equals(o)) return p;
        return null;
    }

    /** Number of PCs with a token. */
    int pairedCount() {
        int n = 0;
        for (Pc p : pcs) if (p.paired()) n++;
        return n;
    }

    // ---------- changing ----------

    boolean select(String id) {
        if (byId(id) == null) return false;
        active = id;
        return true;
    }

    /**
     * A pairing succeeded: the PC with the same address (origin) is updated — no duplicate, its name and wake
     * data stay — otherwise a new PC is added. The PC becomes the selected one. null: the list is full.
     */
    Pc add(String baseUrl, String token, String name, Ids ids) {
        Pc p = byOrigin(baseUrl);
        if (p == null) {
            if (pcs.size() >= MAX) return null;
            p = new Pc();
            p.id = freshId(ids);
            pcs.add(p);
        }
        p.baseUrl = baseUrl == null ? "" : baseUrl;
        p.token = token == null ? "" : token;
        if (!p.customName && name != null && !name.trim().isEmpty()) p.name = name.trim();
        if (p.name.isEmpty()) p.name = shortAddr(p.baseUrl);
        active = p.id;
        return p;
    }

    /** Forgets a PC (its token goes with it). The selection moves to the next PC of the ring. */
    boolean forget(String id) {
        Pc p = byId(id);
        if (p == null) return false;
        int i = pcs.indexOf(p);
        boolean wasActive = p.id.equals(activeId());
        pcs.remove(i);
        if (wasActive) active = pcs.isEmpty() ? "" : pcs.get(i % pcs.size()).id;
        return true;
    }

    /**
     * The PC with this id revoked the phone: its token is dropped only while it is still the one the request was sent
     * with. A late answer must not touch another PC selected since (or the same PC paired again).
     */
    boolean revoke(String id, String token) {
        Pc p = byId(id);
        if (p == null || token == null || token.isEmpty() || !token.equals(p.token)) return false;
        p.token = "";
        return true;
    }

    boolean rename(String id, String name) {
        Pc p = byId(id);
        String n = name == null ? "" : name.trim();
        if (p == null || n.isEmpty()) return false;
        if (n.length() > 40) n = n.substring(0, 40);
        p.name = n;
        p.customName = true;
        return true;
    }

    /** The agent told its host name: replaces only a name the person did not type. */
    boolean hostName(String id, String host) {
        Pc p = byId(id);
        String n = host == null ? "" : host.trim();
        if (p == null || p.customName || n.isEmpty() || n.length() > 40 || n.equals(p.name)) return false;
        p.name = n;
        return true;
    }

    /** Next (dir > 0) or previous (dir < 0) PC after the selected one, with a ring; "" for an empty list. */
    String neighbour(int dir) {
        if (pcs.isEmpty()) return "";
        int i = pcs.indexOf(active());
        int n = pcs.size();
        return pcs.get(((i + (dir < 0 ? -1 : 1)) % n + n) % n).id;
    }

    // ---------- JSON ----------

    String toJson() {
        try {
            JSONArray a = new JSONArray();
            for (Pc p : pcs) a.put(p.json());
            return new JSONObject().put("v", 1).put("active", activeId()).put("pcs", a).toString();
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
    }

    /** null for garbage: the caller keeps the old keys. */
    static PcList parse(String json) {
        if (json == null || json.isEmpty()) return null;
        try {
            JSONObject o = new JSONObject(json);
            JSONArray a = o.optJSONArray("pcs");
            PcList l = new PcList();
            if (a != null) {
                for (int i = 0; i < a.length() && l.pcs.size() < MAX; i++) {
                    JSONObject x = a.optJSONObject(i);
                    if (x == null) continue;
                    Pc p = Pc.of(x);
                    if (p.id.isEmpty() || l.byId(p.id) != null) continue;
                    l.pcs.add(p);
                }
            }
            l.active = o.optString("active", "");
            if (l.byId(l.active) == null) l.active = l.pcs.isEmpty() ? "" : l.pcs.get(0).id;
            return l;
        } catch (JSONException e) {
            return null;
        }
    }

    // ---------- loading with the transfer from 1.3 ----------

    /** Result of {@link #load}: the list and whether it is in the storage (false — old single pairing in use). */
    static final class Loaded {
        final PcList list;
        final boolean stored;
        Loaded(PcList list, boolean stored) { this.list = list; this.stored = stored; }
    }

    /**
     * Reads the list. No list yet but an old single pairing → it becomes the first PC; the old keys are removed only
     * after the list was written. Writing failed → the list stays only in memory (stored=false), the old keys remain
     * and the transfer is tried again on the next start (or on the next {@link #save}).
     */
    static Loaded load(Store s, Ids ids) {
        String json = s.get(KEY);
        PcList l = parse(json);
        if (l != null) {
            // the list is there: old keys left by a failed removal are removed now (repeat of the transfer)
            if (hasOld(s)) s.write(Collections.<String, String>emptyMap(), OLD_KEYS);
            return new Loaded(l, true);
        }
        l = new PcList();
        String base = nz(s.get("baseUrl"));
        if (base.isEmpty()) return new Loaded(l, json == null);
        Pc p = new Pc();
        p.id = l.freshId(ids);
        p.baseUrl = base;
        p.token = nz(s.get("token"));
        p.wakeMac = nz(s.get("wakeMac"));
        p.wakeBroadcast = nz(s.get("wakeBroadcast"));
        p.typedAddress = nz(s.get("typedAddress"));
        p.name = shortAddr(base);
        l.pcs.add(p);
        l.active = p.id;
        Map<String, String> put = new HashMap<>();
        put.put(KEY, l.toJson());
        if (!s.write(put, Collections.<String>emptyList())) return new Loaded(l, false);
        s.write(Collections.<String, String>emptyMap(), OLD_KEYS);
        return new Loaded(l, true);
    }

    /**
     * Writes the list. While the transfer has not been written (stored=false) the write also removes the old keys;
     * if it fails again, the selected PC goes back into the old keys so a launcher restart works as before.
     */
    static boolean save(Store s, PcList l, boolean stored) {
        Map<String, String> put = new HashMap<>();
        put.put(KEY, l.toJson());
        if (s.write(put, stored ? Collections.<String>emptyList() : OLD_KEYS)) return true;
        if (stored) return false;
        Pc a = l.active();
        if (a == null) return false;
        Map<String, String> old = new HashMap<>();
        old.put("baseUrl", a.baseUrl);
        old.put("token", a.token);
        old.put("wakeMac", a.wakeMac);
        old.put("wakeBroadcast", a.wakeBroadcast);
        s.write(old, Collections.<String>emptyList());
        return false;
    }

    private static boolean hasOld(Store s) {
        for (String k : OLD_KEYS) if (s.get(k) != null) return true;
        return false;
    }

    private String freshId(Ids ids) {
        for (int i = 0; i < 16; i++) {
            String id = ids.next();
            if (id != null && !id.isEmpty() && byId(id) == null) return id;
        }
        // the generator keeps repeating itself: a counter is still unique
        int n = pcs.size() + 1;
        while (byId("pc" + n) != null) n++;
        return "pc" + n;
    }

    private static String nz(String s) { return s == null ? "" : s; }

    /** "http://192.168.1.10:8765/" → "192.168.1.10" (the first name of a PC paired by address). */
    static String shortAddr(String base) {
        String s = nz(base).replaceFirst("^https?://", "");
        int slash = s.indexOf('/');
        if (slash >= 0) s = s.substring(0, slash);
        int colon = s.lastIndexOf(':');
        if (colon > 0) s = s.substring(0, colon);
        return s;
    }
}
