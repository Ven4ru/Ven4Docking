package ru.ven4tools.docking.camera;

import android.Manifest;
import android.content.Context;
import android.content.pm.PackageManager;
import android.hardware.camera2.CameraAccessException;
import android.hardware.camera2.CameraCaptureSession;
import android.hardware.camera2.CameraCharacteristics;
import android.hardware.camera2.CameraDevice;
import android.hardware.camera2.CameraManager;
import android.hardware.camera2.CaptureRequest;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.hardware.display.DisplayManager;
import android.media.MediaCodec;
import android.media.MediaCodecInfo;
import android.media.MediaCodecList;
import android.media.MediaFormat;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.HandlerThread;
import android.util.Range;
import android.util.Size;
import android.view.Display;
import android.view.Surface;

import java.nio.ByteBuffer;
import java.util.Collections;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

/**
 * Camera2 → MediaCodec (H.264, Surface input) → frames for the sink. Nothing is written to files:
 * encoded frames go only to the sink (the WebSocket). One instance — one camera session.
 */
final class Pipeline {
    private static final String AVC = MediaFormat.MIMETYPE_VIDEO_AVC;
    /** A key frame every 2 s (and on request of the agent). */
    private static final long KEY_EVERY_US = 2_000_000;
    /** MediaFormat.KEY_MAX_FPS_TO_ENCODER (public since API 29, understood by the Surface input since Android 5). */
    private static final String MAX_FPS_TO_ENCODER = "max-fps-to-encoder";

    interface Sink {
        /** Annex-B data of one frame (SPS/PPS already in front of a key frame). Called on the encoder thread. */
        void onFrame(boolean key, long ptsUs, byte[] packet);

        void onError(String why);
    }

    /** What to stream with: the camera, its mode and the upright rotation. */
    static final class Plan {
        final String cameraId;
        final Protocol.Mode mode;
        final int rotation;
        final String encoder;

        Plan(String cameraId, Protocol.Mode mode, int rotation, String encoder) {
            this.cameraId = cameraId;
            this.mode = mode;
            this.rotation = rotation;
            this.encoder = encoder;
        }
    }

    private final Context ctx;
    private final Sink sink;
    private HandlerThread camThread;
    private Handler camHandler;
    private CameraDevice device;
    private CameraCaptureSession session;
    private MediaCodec codec;
    private Surface input;
    private Thread drainThread;
    private volatile boolean running;
    private volatile int frames;
    /** Counted down when openCamera answered (a camera opened after stop() is closed at once). */
    private final CountDownLatch answered = new CountDownLatch(1);

    Pipeline(Context ctx, Sink sink) {
        this.ctx = ctx;
        this.sink = sink;
    }

    // ---------- choosing the camera and the mode ----------

    /**
     * camera: "front" | "back" | an id from CameraManager. Null when there is no camera at all;
     * plan.mode == null when neither 720p30 nor 480p15 can be encoded ("не поддерживается").
     */
    static Plan plan(Context ctx, String camera, String quality) throws CameraAccessException {
        CameraManager cm = (CameraManager) ctx.getSystemService(Context.CAMERA_SERVICE);
        String[] ids = cm.getCameraIdList();
        if (ids.length == 0) return null;
        String id = null;
        int wantFacing = "back".equals(camera) ? CameraCharacteristics.LENS_FACING_BACK : CameraCharacteristics.LENS_FACING_FRONT;
        for (String x : ids) if (x.equals(camera)) id = x;
        if (id == null) {
            for (String x : ids) {
                Integer f = cm.getCameraCharacteristics(x).get(CameraCharacteristics.LENS_FACING);
                if (f != null && f == wantFacing) { id = x; break; }
            }
        }
        if (id == null) id = ids[0];
        CameraCharacteristics cc = cm.getCameraCharacteristics(id);
        StreamConfigurationMap map = cc.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
        String hdEnc = encoderFor(Protocol.HD), sdEnc = encoderFor(Protocol.SD);
        boolean hd = hdEnc != null && cameraHas(map, Protocol.HD);
        boolean sd = sdEnc != null && cameraHas(map, Protocol.SD);
        Protocol.Mode m = Protocol.pick(quality, hd, sd);
        Integer sensor = cc.get(CameraCharacteristics.SENSOR_ORIENTATION);
        Integer facing = cc.get(CameraCharacteristics.LENS_FACING);
        int rot = Protocol.rotation(sensor == null ? 0 : sensor, displayDegrees(ctx),
                facing != null && facing == CameraCharacteristics.LENS_FACING_FRONT);
        return new Plan(id, m, rot, m == Protocol.HD ? hdEnc : m == Protocol.SD ? sdEnc : null);
    }

    private static boolean cameraHas(StreamConfigurationMap map, Protocol.Mode m) {
        if (map == null) return false;
        Size[] sizes = map.getOutputSizes(MediaCodec.class);
        if (sizes == null) return false;
        for (Size s : sizes) if (s.getWidth() == m.w && s.getHeight() == m.h) return true;
        return false;
    }

    /** Name of an H.264 encoder for the mode, hardware first; null when none can. */
    private static String encoderFor(Protocol.Mode m) {
        String soft = null;
        for (MediaCodecInfo info : new MediaCodecList(MediaCodecList.REGULAR_CODECS).getCodecInfos()) {
            if (!info.isEncoder()) continue;
            boolean avc = false;
            for (String t : info.getSupportedTypes()) if (t.equalsIgnoreCase(AVC)) avc = true;
            if (!avc) continue;
            MediaCodecInfo.VideoCapabilities vc;
            try {
                vc = info.getCapabilitiesForType(AVC).getVideoCapabilities();
            } catch (IllegalArgumentException e) {
                continue;
            }
            if (vc == null || !vc.areSizeAndRateSupported(m.w, m.h, m.fps)) continue;
            if (isHardware(info)) return info.getName();
            if (soft == null) soft = info.getName();
        }
        return soft;
    }

    private static boolean isHardware(MediaCodecInfo info) {
        if (Build.VERSION.SDK_INT >= 29) return info.isHardwareAccelerated();
        String n = info.getName().toLowerCase(java.util.Locale.ROOT);
        return !(n.startsWith("omx.google.") || n.startsWith("c2.android.") || n.contains(".sw."));
    }

    private static int displayDegrees(Context ctx) {
        DisplayManager dm = (DisplayManager) ctx.getSystemService(Context.DISPLAY_SERVICE);
        Display d = dm == null ? null : dm.getDisplay(Display.DEFAULT_DISPLAY);
        int r = d == null ? Surface.ROTATION_0 : d.getRotation();
        return r == Surface.ROTATION_90 ? 90 : r == Surface.ROTATION_180 ? 180 : r == Surface.ROTATION_270 ? 270 : 0;
    }

    // ---------- running ----------

    /** Opens the camera and the encoder; errors come to sink.onError. */
    void start(final Plan plan) throws Exception {
        if (ctx.checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            throw new SecurityException("no CAMERA permission");
        }
        Protocol.Mode m = plan.mode;
        MediaFormat f = MediaFormat.createVideoFormat(AVC, m.w, m.h);
        f.setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface);
        f.setInteger(MediaFormat.KEY_BIT_RATE, m.kbps * 1000);
        f.setInteger(MediaFormat.KEY_FRAME_RATE, m.fps);
        f.setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 2);
        // Surface input takes every camera frame: a camera without a 15 fps range would give 480p15 at 30 fps
        f.setFloat(MAX_FPS_TO_ENCODER, m.fps);
        codec = MediaCodec.createByCodecName(plan.encoder);
        codec.configure(f, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE);
        input = codec.createInputSurface();
        codec.start();
        running = true;
        drainThread = new Thread(this::drain, "cam-encode");
        drainThread.start();

        camThread = new HandlerThread("cam");
        camThread.start();
        camHandler = new Handler(camThread.getLooper());
        CameraManager cm = (CameraManager) ctx.getSystemService(Context.CAMERA_SERVICE);
        final Range<Integer> fps = fpsRange(cm.getCameraCharacteristics(plan.cameraId), m.fps);
        cm.openCamera(plan.cameraId, new CameraDevice.StateCallback() {
            @Override
            public void onOpened(CameraDevice d) {
                answered.countDown();
                if (!running) { d.close(); return; }
                device = d;
                openSession(d, fps);
            }

            @Override
            public void onDisconnected(CameraDevice d) {
                answered.countDown();
                d.close();
                if (running) sink.onError("камеру забрало другое приложение");
            }

            @Override
            public void onError(CameraDevice d, int error) {
                answered.countDown();
                d.close();
                if (running) sink.onError("камера не открылась (" + error + ")");
            }
        }, camHandler);
    }

    @SuppressWarnings("deprecation") // createCaptureSession(List…) keeps API 24 support
    private void openSession(CameraDevice d, final Range<Integer> fps) {
        try {
            d.createCaptureSession(Collections.singletonList(input), new CameraCaptureSession.StateCallback() {
                @Override
                public void onConfigured(CameraCaptureSession s) {
                    if (!running) return;
                    session = s;
                    try {
                        CaptureRequest.Builder b = d.createCaptureRequest(CameraDevice.TEMPLATE_RECORD);
                        b.addTarget(input);
                        if (fps != null) b.set(CaptureRequest.CONTROL_AE_TARGET_FPS_RANGE, fps);
                        s.setRepeatingRequest(b.build(), null, camHandler);
                    } catch (CameraAccessException | IllegalStateException e) {
                        sink.onError("камера не запустилась");
                    }
                }

                @Override
                public void onConfigureFailed(CameraCaptureSession s) {
                    if (running) sink.onError("камера не поддерживает этот режим");
                }
            }, camHandler);
        } catch (CameraAccessException | IllegalStateException e) {
            if (running) sink.onError("камера не запустилась");
        }
    }

    /** The AE range whose top is the mode's rate, the steadiest one ([30,30] before [15,30]). */
    private static Range<Integer> fpsRange(CameraCharacteristics cc, int fps) {
        Range<Integer>[] ranges = cc.get(CameraCharacteristics.CONTROL_AE_AVAILABLE_TARGET_FPS_RANGES);
        if (ranges == null) return null;
        Range<Integer> best = null;
        for (Range<Integer> r : ranges) {
            if (r.getUpper() != fps) continue;
            if (best == null || r.getLower() > best.getLower()) best = r;
        }
        return best;
    }

    /** Encoder output → sink; SPS/PPS (codec config) is kept and put in front of every key frame. */
    private void drain() {
        MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        byte[] config = null;
        long lastKey = Long.MIN_VALUE, asked = Long.MIN_VALUE;
        try {
            while (running) {
                int i = codec.dequeueOutputBuffer(info, 100_000);
                if (i < 0) continue;
                ByteBuffer buf = codec.getOutputBuffer(i);
                if (buf != null && info.size > 0) {
                    byte[] data = new byte[info.size];
                    buf.position(info.offset);
                    buf.limit(info.offset + info.size);
                    buf.get(data);
                    if ((info.flags & MediaCodec.BUFFER_FLAG_CODEC_CONFIG) != 0) {
                        config = data;
                    } else {
                        boolean key = (info.flags & MediaCodec.BUFFER_FLAG_KEY_FRAME) != 0 || Protocol.startsClean(data, 0, data.length);
                        long pts = info.presentationTimeUs;
                        if (key) lastKey = pts;
                        // some encoders (the software ones of the emulator among them) ignore KEY_I_FRAME_INTERVAL:
                        // a key frame every 2 s is asked for explicitly
                        else if (lastKey != Long.MIN_VALUE && pts - lastKey >= KEY_EVERY_US && pts - asked >= KEY_EVERY_US / 2) {
                            asked = pts;
                            requestKey();
                        }
                        frames++;
                        sink.onFrame(key, info.presentationTimeUs, Protocol.packet(key, info.presentationTimeUs, config, data, 0, data.length));
                    }
                }
                codec.releaseOutputBuffer(i, false);
                if ((info.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) break;
            }
        } catch (IllegalStateException e) {
            if (running) sink.onError("кодер остановился");
        }
    }

    /** Frames encoded since the last call (for the frame rate). */
    int takeFrames() {
        int n = frames;
        frames = 0;
        return n;
    }

    void requestKey() {
        MediaCodec c = codec;
        if (c == null) return;
        Bundle b = new Bundle();
        b.putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0);
        try { c.setParameters(b); } catch (IllegalStateException ignored) { }
    }

    void setRate(int kbps) {
        MediaCodec c = codec;
        if (c == null) return;
        Bundle b = new Bundle();
        b.putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, kbps * 1000);
        try { c.setParameters(b); } catch (IllegalStateException ignored) { }
    }

    /** Closes the camera first (the system camera indicator goes off), then the encoder. */
    void stop() {
        running = false;
        if (camHandler != null) {
            // let a pending openCamera answer on the camera thread: onOpened closes the device itself
            try { answered.await(3, TimeUnit.SECONDS); } catch (InterruptedException ignored) { }
        }
        final CameraCaptureSession s = session;
        final CameraDevice d = device;
        session = null;
        device = null;
        if (camHandler != null) {
            camHandler.post(() -> {
                try { if (s != null) s.close(); } catch (RuntimeException ignored) { }
                if (d != null) d.close();
            });
            camThread.quitSafely();
            try { camThread.join(2000); } catch (InterruptedException ignored) { }
        }
        if (drainThread != null) {
            try { drainThread.join(1000); } catch (InterruptedException ignored) { }
        }
        if (codec != null) {
            try { codec.stop(); } catch (RuntimeException ignored) { }
            codec.release();
            codec = null;
        }
        if (input != null) { input.release(); input = null; }
    }
}
