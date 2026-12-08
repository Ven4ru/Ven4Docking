package ru.ven4tools.docking;

import android.app.Activity;
import android.app.AlertDialog;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Handler;
import android.text.InputType;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.ExecutorService;

/**
 * 1.4 «Несколько ПК» (spec, section 4): the «tongue» at the top edge, the list of PCs (name, state, a tick at the
 * selected one, «+ Добавить ПК»; a tap selects, holding gives «Переименовать» / «Забыть этот ПК») and the short plate
 * with the PC's name after a switch. Shown only with 2+ PCs (the list itself also opens from the corner menu).
 */
final class PcSwitcher {
    interface Listener {
        void select(String id);
        void add();
        /** A PC was forgotten (wasActive: it was the selected one). */
        void forgotten(String id, boolean wasActive);
    }

    private static final int CHECK_TIMEOUT_MS = 3000;
    private static final long PLATE_MS = 1500;
    private static final int SWIPE_DOWN_DP = 24;

    private final Activity a;
    private final Prefs prefs;
    private final ExecutorService io;
    private final Handler ui;
    private final Listener listener;
    private final View tongue;
    private final FrameLayout overlay;
    private final LinearLayout list;
    private final TextView plate;
    /** pcId → "online" | "offline" | "checking"; filled while the list is open. */
    private final Map<String, String> states = new HashMap<>();
    private int generation;
    private final Runnable hidePlate;

    PcSwitcher(Activity a, Prefs prefs, ExecutorService io, Handler ui, Listener listener) {
        this.a = a; this.prefs = prefs; this.io = io; this.ui = ui; this.listener = listener;

        // the tongue: a thin translucent pill in the middle of the top edge, 24 dp
        TextView t = new TextView(a);
        GradientDrawable tb = new GradientDrawable();
        tb.setColor(0x55FFFFFF);
        tb.setCornerRadii(new float[]{0, 0, 0, 0, dp(12), dp(12), dp(12), dp(12)});
        t.setBackground(tb);
        t.setText("⌄");
        t.setTextColor(0xCCFFFFFF);
        t.setTextSize(12);
        t.setGravity(Gravity.CENTER);
        t.setIncludeFontPadding(false);
        t.setContentDescription("Список компьютеров");
        t.setOnTouchListener(tongueTouch());
        tongue = t;

        overlay = new FrameLayout(a);
        overlay.setBackgroundColor(0x99000000);
        overlay.setVisibility(View.GONE);
        overlay.setOnClickListener(v -> close());
        ScrollView sv = new ScrollView(a);
        list = new LinearLayout(a);
        list.setOrientation(LinearLayout.VERTICAL);
        list.setPadding(dp(8), dp(8), dp(8), dp(8));
        GradientDrawable card = new GradientDrawable();
        card.setColor(PairingScreen.CARD);
        card.setCornerRadius(dp(14));
        sv.setBackground(card);
        sv.addView(list, new ScrollView.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        sv.setOnClickListener(v -> { });
        FrameLayout.LayoutParams lp = new FrameLayout.LayoutParams(dp(360), ViewGroup.LayoutParams.WRAP_CONTENT,
                Gravity.TOP | Gravity.CENTER_HORIZONTAL);
        lp.setMargins(0, dp(10), 0, dp(10));
        overlay.addView(sv, lp);

        plate = new TextView(a);
        plate.setTextColor(Color.WHITE);
        plate.setTextSize(18);
        plate.setTypeface(Typeface.DEFAULT_BOLD);
        plate.setPadding(dp(18), dp(8), dp(18), dp(8));
        GradientDrawable pb = new GradientDrawable();
        pb.setColor(0xDD14182A);
        pb.setCornerRadius(dp(18));
        plate.setBackground(pb);
        plate.setVisibility(View.GONE);
        hidePlate = () -> plate.setVisibility(View.GONE);
    }

    private int dp(int v) { return Math.round(v * a.getResources().getDisplayMetrics().density); }

    /** Adds the tongue, the plate and the list over the panel (call after the panel's views). */
    void attach(FrameLayout root) {
        detach();
        FrameLayout.LayoutParams tl = new FrameLayout.LayoutParams(dp(72), dp(24), Gravity.TOP | Gravity.CENTER_HORIZONTAL);
        root.addView(tongue, tl);
        FrameLayout.LayoutParams pl = new FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP | Gravity.CENTER_HORIZONTAL);
        pl.setMargins(0, dp(30), 0, 0);
        root.addView(plate, pl);
        root.addView(overlay, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        refresh();
    }

    void detach() {
        for (View v : new View[]{tongue, plate, overlay}) {
            if (v.getParent() instanceof ViewGroup) ((ViewGroup) v.getParent()).removeView(v);
        }
        overlay.setVisibility(View.GONE);
    }

    /** The tongue only with 2+ PCs. */
    void refresh() {
        tongue.setVisibility(prefs.pcCount() >= 2 ? View.VISIBLE : View.GONE);
        if (isOpen()) fill();
    }

    boolean isOpen() { return overlay.getVisibility() == View.VISIBLE; }

    /** «<имя ПК>» for 1.5 s. */
    void showName(String name) {
        if (name == null || name.isEmpty()) return;
        plate.setText(name);
        plate.setVisibility(View.VISIBLE);
        plate.bringToFront();
        ui.removeCallbacks(hidePlate);
        ui.postDelayed(hidePlate, PLATE_MS);
    }

    void open() {
        if (overlay.getParent() == null) return;
        overlay.setVisibility(View.VISIBLE);
        overlay.bringToFront();
        states.clear();
        fill();
        check();
    }

    void close() {
        generation++;
        overlay.setVisibility(View.GONE);
        Screen.immersive(a);
    }

    private View.OnTouchListener tongueTouch() {
        final float[] y0 = new float[1];
        final boolean[] done = new boolean[1];
        return (v, e) -> {
            switch (e.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    y0[0] = e.getRawY();
                    done[0] = false;
                    return true;
                case MotionEvent.ACTION_MOVE:
                    if (!done[0] && e.getRawY() - y0[0] > dp(SWIPE_DOWN_DP)) { done[0] = true; open(); }
                    return true;
                case MotionEvent.ACTION_UP:
                    if (!done[0]) open();
                    return true;
                default:
                    return true;
            }
        };
    }

    // ---------- the list ----------

    private void fill() {
        list.removeAllViews();
        TextView head = new TextView(a);
        head.setText("Компьютеры");
        head.setTextColor(PairingScreen.MUTE);
        head.setTextSize(13);
        head.setPadding(dp(10), dp(4), dp(10), dp(6));
        list.addView(head);
        String activeId = prefs.activeId();
        for (final PcList.Pc p : prefs.pcs()) {
            LinearLayout row = new LinearLayout(a);
            row.setOrientation(LinearLayout.HORIZONTAL);
            row.setGravity(Gravity.CENTER_VERTICAL);
            row.setPadding(dp(10), dp(10), dp(10), dp(10));
            row.setMinimumHeight(dp(48));
            TextView tick = new TextView(a);
            tick.setText(p.id.equals(activeId) ? "✓" : "");
            tick.setTextColor(PairingScreen.ACC);
            tick.setTextSize(18);
            row.addView(tick, new LinearLayout.LayoutParams(dp(26), ViewGroup.LayoutParams.WRAP_CONTENT));
            LinearLayout col = new LinearLayout(a);
            col.setOrientation(LinearLayout.VERTICAL);
            TextView name = new TextView(a);
            name.setText(p.name.isEmpty() ? PcList.shortAddr(p.baseUrl) : p.name);
            name.setTextColor(PairingScreen.TEXT);
            name.setTextSize(16);
            col.addView(name);
            TextView st = new TextView(a);
            st.setText(stateText(p));
            st.setTextColor(stateColor(p));
            st.setTextSize(12);
            col.addView(st);
            row.addView(col, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
            row.setOnClickListener(v -> { close(); listener.select(p.id); });
            row.setOnLongClickListener(v -> { actions(p); return true; });
            list.addView(row);
        }
        TextView add = new TextView(a);
        boolean full = prefs.full();
        add.setText(full ? "Можно привязать до " + PcList.MAX + " ПК" : "+ Добавить ПК");
        add.setTextColor(full ? PairingScreen.MUTE : PairingScreen.ACC);
        add.setTextSize(16);
        add.setPadding(dp(36), dp(12), dp(10), dp(12));
        if (!full) add.setOnClickListener(v -> { close(); listener.add(); });
        list.addView(add);
    }

    private String stateText(PcList.Pc p) {
        if (!p.paired()) return "не привязан";
        String s = states.get(p.id);
        if ("online".equals(s)) return "на связи";
        if ("offline".equals(s)) return "не в сети";
        return "проверяю…";
    }

    private int stateColor(PcList.Pc p) {
        String s = states.get(p.id);
        if (!p.paired() || "offline".equals(s)) return PairingScreen.WARN;
        if ("online".equals(s)) return Color.rgb(98, 209, 130);
        return PairingScreen.MUTE;
    }

    /** Asks every PC whether it answers (the page of the agent, no token). */
    private void check() {
        final int gen = ++generation;
        for (final PcList.Pc p : prefs.pcs()) {
            if (!p.paired()) continue;
            states.put(p.id, "checking");
            io.execute(() -> {
                boolean up;
                try { up = Http.get(p.baseUrl, null, CHECK_TIMEOUT_MS).ok(); } catch (Exception e) { up = false; }
                final boolean online = up;
                ui.post(() -> {
                    if (gen != generation || !isOpen()) return;
                    states.put(p.id, online ? "online" : "offline");
                    fill();
                });
            });
        }
    }

    private AlertDialog.Builder dialog() {
        return new AlertDialog.Builder(a, android.R.style.Theme_DeviceDefault_Dialog_Alert);
    }

    private void actions(final PcList.Pc p) {
        String[] items = {"Переименовать", "Забыть этот ПК", "Отмена"};
        dialog().setTitle(p.name).setItems(items, (d, which) -> {
            if (which == 0) rename(p);
            else if (which == 1) forget(p);
        }).show().setOnDismissListener(d -> Screen.immersive(a));
    }

    private void rename(final PcList.Pc p) {
        final EditText e = new EditText(a);
        e.setSingleLine(true);
        e.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_SENTENCES);
        e.setText(p.name);
        e.setSelection(e.getText().length());
        dialog().setTitle("Имя компьютера").setView(e)
                .setPositiveButton("Сохранить", (d, w) -> { prefs.rename(p.id, e.getText().toString()); refresh(); })
                .setNegativeButton("Отмена", null)
                .show().setOnDismissListener(d -> Screen.immersive(a));
    }

    private void forget(final PcList.Pc p) {
        dialog().setTitle("Забыть «" + p.name + "»?")
                .setMessage("Телефон перестанет показывать панель этого ПК. Сам ПК об этом не узнает — отозвать телефон "
                        + "можно в Ven4Docking на том ПК («Телефоны»). Привязать снова — через «+ Добавить ПК».")
                .setPositiveButton("Забыть", (d, w) -> {
                    boolean wasActive = p.id.equals(prefs.activeId());
                    if (prefs.forget(p.id)) {
                        close();
                        refresh();
                        listener.forgotten(p.id, wasActive);
                    }
                })
                .setNegativeButton("Отмена", null)
                .show().setOnDismissListener(d -> Screen.immersive(a));
    }
}
