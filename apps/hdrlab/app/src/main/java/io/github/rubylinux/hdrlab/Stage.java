package io.github.rubylinux.hdrlab;

import android.content.Context;
import android.graphics.Color;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.view.Gravity;
import android.view.SurfaceControl;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.TextView;

/**
 * Black, with one card in the middle, for as long as its budget allows. Never changes screen
 * brightness and never keeps the screen awake.
 */
final class Stage extends FrameLayout {
    static final long LIT_MS = 8_000, REST_MS = 5_000;        // a card, over all its paths together
    static final long HOLD_MS = 60_000, HOLD_REST_MS = 10_000; // the ramp card for HDR check
    static final long SWITCH_MS = 500;                         // at most two new pictures a second
    private static final long LABEL_MS = 2_500;

    static Budget cardBudget(int boot, Budget.Store store) { return new Budget(LIT_MS, REST_MS, SWITCH_MS, boot, store); }
    /** A hold is one full stretch, or HDR check would run out of time. */
    static Budget holdBudget(int boot, Budget.Store store) { return new Budget(HOLD_MS, HOLD_REST_MS, HOLD_MS, boot, store); }

    interface Listener {
        /** withSdr: the ordinary SDR square was beside the card. */
        void onNote(Card card, Route route, boolean withSdr, String note, boolean failed);
        void onTimeUp();
    }

    private static Thread stuck; // one that didn't stop in time
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Listener listener;
    private final Budget budget;
    private final boolean hold;
    private final TextView label;
    private final View sdrWhite;
    private SurfaceView surface;
    private Player player;
    private Card card;
    private Route route;
    private boolean besideSdr, active, resting;
    private long lastStart = -SWITCH_MS;

    /** @param hold for HDR check: only ever shows the ramp, which goes no brighter than SDR white */
    Stage(Context context, Listener listener, Budget budget, boolean hold) {
        super(context);
        this.listener = listener;
        this.budget = budget;
        this.hold = hold;
        setBackgroundColor(Color.BLACK);
        label = Ui.text(context, 13, 0xFF5C646C);
        label.setGravity(Gravity.CENTER);
        sdrWhite = new View(context);
        sdrWhite.setBackgroundColor(Color.WHITE);
        sdrWhite.setVisibility(GONE);
        addView(sdrWhite);
        LayoutParams lp = new LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT, Gravity.BOTTOM | Gravity.CENTER_HORIZONTAL);
        lp.bottomMargin = Ui.dp(context, 10);
        addView(label, lp);
    }

    /** A card is lit, or about to be. */
    boolean showing() { return active; }
    /** Black for a while because the last card used up its time. The next one starts by itself. */
    boolean resting() { return resting; }
    boolean lit() { return surface != null; }
    Card card() { return card; }
    Route route() { return route; }

    /** Shows a card, or switches path on the same card, within what is left of its time. */
    void show(Card wanted, Route route) {
        removeCard();
        this.card = hold ? Card.RAMP : wanted;
        this.route = route;
        if (card != Card.HIGHLIGHT) besideSdr = false;
        active = true;
        long now = SystemClock.elapsedRealtime(), rest = budget.restNeeded(now);
        resting = rest > 0;
        if (resting) say("The screen is resting. " + route + " starts in " + (rest + 999) / 1000 + " seconds.", true);
        else name();
        long wait = Math.max(rest, lastStart + SWITCH_MS - now);
        if (wait > 0) handler.postDelayed(this::begin, wait);
        else begin();
    }

    private void name() {
        say(route + "  " + route.title + (besideSdr ? "\nThe right-hand square is a normal SDR layer. A tie with it, or a little dimmer, is fine." : ""), besideSdr);
    }

    private void begin() {
        // The handler's clock and the budget's can differ by a moment, so this may be early.
        long early = budget.restNeeded(SystemClock.elapsedRealtime());
        if (early > 0) {
            handler.postDelayed(this::begin, early);
            return;
        }
        if (stuck != null && stuck.isAlive()) {
            active = resting = false;
            say("The last picture hasn't stopped yet. Wait a moment and try again, or close HDR Lab and open it again.", true);
            return;
        }
        stuck = null;
        if (resting) name();
        resting = false;
        long now = SystemClock.elapsedRealtime();
        lastStart = now;
        budget.start(now);
        handler.postDelayed(this::timeUp, budget.left(now));
        final Card card = this.card;
        final Route route = this.route;
        final boolean withSdr = besideSdr;
        surface = new SurfaceView(getContext()); // a new one each time, so nothing is left over from the last route
        surface.getHolder().addCallback(new SurfaceHolder.Callback() {
            @Override public void surfaceCreated(SurfaceHolder holder) {
                player = new Player(getContext().getApplicationContext(), holder.getSurface(), card, route, (note, failed) -> {
                    if (failed) say(route + "  " + route.title + "\n" + note, true);
                    listener.onNote(card, route, withSdr, note, failed);
                });
                player.start();
            }
            @Override public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {}
            @Override public void surfaceDestroyed(SurfaceHolder holder) { stopPlayer(); }
        });
        addView(surface, 0, new LayoutParams(1, 1)); // sized in onMeasure
        sdrWhite.setVisibility(withSdr ? VISIBLE : GONE);
    }

    /** Adds or removes the white square that is an ordinary app layer instead of part of the card. */
    void toggleSdrWhite() {
        if (!active || resting || card != Card.HIGHLIGHT) return;
        besideSdr = !besideSdr;
        show(card, route);
    }

    void clear() {
        removeCard();
        label.setText("");
    }

    private void timeUp() {
        removeCard();
        say(getContext().getString(hold ? R.string.hold_over : R.string.time_up), true);
        listener.onTimeUp();
    }

    private void removeCard() {
        handler.removeCallbacksAndMessages(null);
        active = resting = false;
        sdrWhite.setVisibility(GONE);
        if (surface != null) {
            SurfaceView old = surface;
            surface = null;
            black(old); // first, because stopping the player can take a moment
            budget.stop(SystemClock.elapsedRealtime());
            removeView(old); // calls surfaceDestroyed, if there was a surface
        }
        stopPlayer();
    }

    /** Hides the picture right away, without waiting for this thread to draw. Nothing but black is behind it. */
    private static void black(SurfaceView view) {
        SurfaceControl layer = view.getSurfaceControl();
        if (layer == null || !layer.isValid()) return;
        try (SurfaceControl.Transaction t = new SurfaceControl.Transaction()) {
            t.setVisibility(layer, false).apply();
        }
    }

    private void stopPlayer() {
        if (player != null && !player.finish()) stuck = player;
        player = null;
    }

    private void say(String text, boolean stay) {
        label.setText(text);
        label.setVisibility(VISIBLE);
        // Gone soon, so that only the card's own layer is left on the screen.
        if (!stay) handler.postDelayed(() -> label.setVisibility(INVISIBLE), LABEL_MS);
    }

    @Override protected void onMeasure(int widthSpec, int heightSpec) {
        // 16:9 as large as fits; four fifths of the width with the SDR square beside it.
        int w = MeasureSpec.getSize(widthSpec), h = MeasureSpec.getSize(heightSpec), room = besideSdr ? w * 4 / 5 : w;
        int sw = Math.min(room, h * 16 / 9) / 2 * 2, sh = sw * 9 / 16 / 2 * 2;
        int a = sw * 3 / 20; // the size of the card's own squares
        if (surface != null) place(surface, (room - sw) / 2, (h - sh) / 2, sw, sh);
        place(sdrWhite, room + (w - room - a) / 2, (h - a) / 2, a, a);
        super.onMeasure(widthSpec, heightSpec);
    }

    private static void place(View v, int x, int y, int w, int h) {
        LayoutParams p = (LayoutParams) v.getLayoutParams();
        p.gravity = Gravity.TOP | Gravity.LEFT;
        p.leftMargin = x;
        p.topMargin = y;
        p.width = w;
        p.height = h;
    }

    @Override protected void onDetachedFromWindow() {
        clear();
        super.onDetachedFromWindow();
    }
}
