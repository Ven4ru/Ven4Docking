package ru.ven4tools.docking.camera;

import android.Manifest;
import android.app.Activity;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Bundle;

import java.util.ArrayList;
import java.util.List;

/**
 * Transparent: the system question about the camera on the first start (and about notifications
 * on Android 13+, so that «Идёт съёмка для ПК» is visible). Opened by the launcher only
 * (signature permission); the launcher checks the result when it comes back on screen.
 */
public class PermissionActivity extends Activity {
    private static final int ASK = 1;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        List<String> want = new ArrayList<>();
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) want.add(Manifest.permission.CAMERA);
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            want.add(Manifest.permission.POST_NOTIFICATIONS);
        }
        if (want.isEmpty() || state != null) { finish(); return; }
        requestPermissions(want.toArray(new String[0]), ASK);
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        finish();
    }
}
