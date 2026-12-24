package io.github.rubylinux.hdrlab;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.graphics.drawable.StateListDrawable;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import android.widget.TextView;

/** Colours, sizes and the few kinds of view the app uses. */
final class Ui {
    static final int BACK = 0xFF0D1013, RAISED = 0xFF181D22, LINE = 0xFF2A3138;
    static final int TEXT = 0xFFE4E8EB, QUIET = 0xFF9BA6B0, ACCENT = 0xFFEDB95E, ON_ACCENT = 0xFF1B1405;

    private Ui() {}

    static int dp(Context c, float v) { return Math.round(v * c.getResources().getDisplayMetrics().density); }

    static TextView text(Context c, float sp, int colour) {
        TextView t = new TextView(c);
        t.setTextSize(sp);
        t.setTextColor(colour);
        t.setLineSpacing(0, 1.15f);
        return t;
    }

    static TextView text(Context c, float sp, int colour, CharSequence s) {
        TextView t = text(c, sp, colour);
        t.setText(s);
        return t;
    }

    static TextView heading(Context c, float sp, CharSequence s) {
        TextView t = text(c, sp, TEXT, s);
        t.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        t.setAccessibilityHeading(true);
        return t;
    }

    static LinearLayout column(Context c) {
        LinearLayout l = new LinearLayout(c);
        l.setOrientation(LinearLayout.VERTICAL);
        return l;
    }

    static LinearLayout row(Context c) {
        LinearLayout l = new LinearLayout(c);
        l.setGravity(Gravity.CENTER_VERTICAL);
        return l;
    }

    /** Rounded block with a clear ring when a gamepad has focus on it. */
    static void surface(View v, int fill, int radiusDp) {
        Context c = v.getContext();
        GradientDrawable plain = shape(c, fill, radiusDp, 0, 0), focused = shape(c, fill, radiusDp, 3, TEXT);
        StateListDrawable states = new StateListDrawable();
        states.addState(new int[] {android.R.attr.state_focused}, focused);
        states.addState(new int[0], plain);
        v.setBackground(new RippleDrawable(ColorStateList.valueOf(0x30FFFFFF), states, shape(c, 0xFFFFFFFF, radiusDp, 0, 0)));
    }

    private static GradientDrawable shape(Context c, int fill, int radius, int stroke, int strokeColour) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fill);
        d.setCornerRadius(dp(c, radius));
        if (stroke > 0) d.setStroke(dp(c, stroke), strokeColour);
        return d;
    }

    static TextView button(Context c, CharSequence s, boolean primary, Runnable action) {
        TextView b = text(c, 15, primary ? ON_ACCENT : TEXT, s);
        b.setTypeface(Typeface.create("sans-serif-medium", Typeface.NORMAL));
        b.setGravity(Gravity.CENTER);
        b.setMinHeight(dp(c, 48));
        b.setPadding(dp(c, 18), dp(c, 8), dp(c, 18), dp(c, 8));
        surface(b, primary ? ACCENT : RAISED, 10);
        clickable(b, action);
        return b;
    }

    /** One of a group of answers. */
    static TextView choice(Context c, CharSequence s, boolean chosen, Runnable action) {
        TextView b = button(c, s, chosen, action);
        b.setTextSize(14);
        b.setSelected(chosen);
        b.setPadding(dp(c, 6), dp(c, 6), dp(c, 6), dp(c, 6));
        b.setMaxLines(2);
        b.setEllipsize(TextUtils.TruncateAt.END);
        return b;
    }

    static void clickable(View v, Runnable action) {
        v.setFocusable(true);
        v.setClickable(true);
        v.setOnClickListener(x -> action.run());
        v.setAccessibilityDelegate(new View.AccessibilityDelegate() {
            @Override public void onInitializeAccessibilityNodeInfo(View host, android.view.accessibility.AccessibilityNodeInfo info) {
                super.onInitializeAccessibilityNodeInfo(host, info);
                info.setClassName("android.widget.Button");
            }
        });
    }

    static LinearLayout.LayoutParams wide(Context c, int top) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        p.topMargin = dp(c, top);
        return p;
    }

    static LinearLayout.LayoutParams share(Context c, float weight, int left) {
        LinearLayout.LayoutParams p = new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, weight);
        p.leftMargin = dp(c, left);
        return p;
    }
}
