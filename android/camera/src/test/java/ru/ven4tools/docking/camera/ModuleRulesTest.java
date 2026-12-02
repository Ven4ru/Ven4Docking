package ru.ven4tools.docking.camera;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertTrue;

import org.junit.Test;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import java.util.stream.Stream;

/**
 * Spec 1.3, section 8: the module never records (no MediaRecorder, no files), has no icon and starts
 * the camera only by the launcher's command. Checked on the sources, the way CI sees them.
 */
public class ModuleRulesTest {
    private static String sources() throws IOException {
        Path dir = Paths.get("src", "main", "java");
        try (Stream<Path> s = Files.walk(dir)) {
            return s.filter(p -> p.toString().endsWith(".java")).map(p -> {
                try {
                    return new String(Files.readAllBytes(p), StandardCharsets.UTF_8);
                } catch (IOException e) {
                    throw new IllegalStateException(e);
                }
            }).collect(Collectors.joining("\n"));
        }
    }

    private static String manifest() throws IOException {
        return new String(Files.readAllBytes(Paths.get("src", "main", "AndroidManifest.xml")), StandardCharsets.UTF_8);
    }

    @Test
    public void noRecordingAndNoFiles() throws IOException {
        String code = sources();
        for (String banned : new String[] {"MediaRecorder", "MediaMuxer", "FileOutputStream", "openFileOutput", "RandomAccessFile",
                "Files.write", "FileWriter", "getExternalFilesDir", "getCacheDir", "getFilesDir", "SharedPreferences"}) {
            assertFalse(banned, code.contains(banned));
        }
    }

    @Test
    public void noIconNoAutostart() throws IOException {
        String m = manifest();
        assertFalse(m.contains("android.intent.action.MAIN"));
        assertFalse(m.contains("android.intent.category.LAUNCHER"));
        assertFalse(m.contains("<receiver"));
        assertFalse(m.contains("BOOT_COMPLETED"));
        assertFalse(m.contains("<intent-filter"));
        assertTrue(m.contains("android:protectionLevel=\"signature\""));
        // every exported component is guarded by the signature permission of the launcher
        Matcher c = Pattern.compile("<(service|activity)[^>]*>", Pattern.DOTALL).matcher(m);
        int n = 0;
        while (c.find()) {
            n++;
            assertTrue(c.group(), c.group().contains("android:permission=\"ru.ven4tools.docking.permission.CAMERA_MODULE\""));
        }
        assertEquals(2, n);
        assertTrue(m.contains("android:foregroundServiceType=\"camera\""));
    }

    @Test
    public void cameraOnlyByTheLaunchersCommand() throws IOException {
        String code = sources();
        // the foreground service (and with it the camera) begins in one place: start() of MSG_START
        assertEquals(1, count(code, "foreground();"));
        assertEquals(1, count(code, "start(b.getString(\"url\")"));
        assertFalse(code.contains("startService("));
        assertFalse(code.contains("startForegroundService("));
        assertFalse(code.contains("onStartCommand"));
    }

    private static int count(String s, String what) {
        int n = 0;
        for (int i = s.indexOf(what); i >= 0; i = s.indexOf(what, i + 1)) n++;
        return n;
    }
}
