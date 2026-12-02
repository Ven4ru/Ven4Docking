package ru.ven4tools.docking;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.List;

/**
 * JSON of the camera part of the bridge (window.DockAndroid, spec 1.3 section 11) without Android
 * APIs except org.json: what the page sends to cameraStart() and what cameraModule() / cameraState()
 * answer. JVM-tested.
 */
final class CameraBridge {
    private CameraBridge() { }

    /** cameraStart() argument: the agent's answer to POST /api/v1/camera/start. */
    static final class Start {
        final String start, quality, camera;

        Start(String start, String quality, String camera) {
            this.start = start;
            this.quality = quality;
            this.camera = camera;
        }
    }

    /**
     * {"start":"<number>","quality":"720p30"|"480p15","camera":"front"|"back"|"<id>"} → Start;
     * null when the start number is missing or odd. Unknown quality → 720p30, no camera → front.
     */
    static Start parseStart(String json) {
        if (json == null) return null;
        try {
            JSONObject o = new JSONObject(json);
            String start = o.optString("start", "");
            if (start.isEmpty() || start.length() > 128 || !printable(start)) return null;
            String q = o.optString("quality", "");
            if (!"480p15".equals(q)) q = "720p30";
            String cam = o.isNull("camera") ? "" : o.optString("camera", "");
            if (cam.isEmpty() || cam.length() > 32 || !printable(cam)) cam = "front";
            return new Start(start, q, cam);
        } catch (JSONException e) {
            return null;
        }
    }

    private static boolean printable(String s) {
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c < 0x21 || c > 0x7e) return false;
        }
        return true;
    }

    /** "http://host:port/" (the paired agent) → "ws://host:port/api/v1/camera"; null for anything else. */
    static String wsUrl(String base) {
        if (base == null || !base.startsWith("http://")) return null;
        String rest = base.substring(7);
        int slash = rest.indexOf('/');
        String hostPort = slash < 0 ? rest : rest.substring(0, slash);
        if (hostPort.isEmpty()) return null;
        return "ws://" + hostPort + "/api/v1/camera";
    }

    /** One camera of the phone for cameraModule(). */
    static final class Cam {
        final String id, facing;

        Cam(String id, String facing) {
            this.id = id;
            this.facing = facing;
        }
    }

    /** cameraModule(): {"installed","version","permission","cameras":[{"id","facing"}]} */
    static String module(boolean installed, String version, boolean permission, List<Cam> cameras) {
        try {
            JSONObject o = new JSONObject();
            o.put("installed", installed);
            o.put("version", installed && version != null ? version : JSONObject.NULL);
            o.put("permission", installed && permission);
            JSONArray a = new JSONArray();
            if (installed && cameras != null) {
                for (Cam c : cameras) a.put(new JSONObject().put("id", c.id).put("facing", c.facing));
            }
            o.put("cameras", a);
            return o.toString();
        } catch (JSONException e) {
            return "{\"installed\":false}";
        }
    }

    /** cameraState(): {"state":"off"|"starting"|"on"|"error","error"?,"fps"?} */
    static String state(String state, String error, int fps) {
        try {
            JSONObject o = new JSONObject().put("state", state);
            if (error != null && !error.isEmpty()) o.put("error", error);
            if ("on".equals(state)) o.put("fps", fps);
            return o.toString();
        } catch (JSONException e) {
            return "{\"state\":\"error\"}";
        }
    }
}
