package io.github.rubylinux.hdrlab;

import android.app.Activity;
import android.app.ActivityOptions;
import android.app.Presentation;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.content.SharedPreferences;
import android.hardware.display.DisplayManager;
import android.net.Uri;
import android.os.Bundle;
import android.provider.Settings;
import android.view.Display;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.window.OnBackInvokedDispatcher;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/** All pages of the app. The page itself is rebuilt whenever something on it changes. */
public final class MainActivity extends Activity implements Stage.Listener, DisplayManager.DisplayListener {
    enum Page { HOME, CARD, COMPARE, CHECK, DETAILS, RESULTS, STAGE }

    private static final int SAVE_REPORT = 1;
    private Results results;
    private DisplayManager displays;
    private FrameLayout root;
    private Page page = Page.HOME;
    private Card card = Card.HIGHLIGHT;
    private Route route = Route.A;
    private Run run = Run.LOW;
    private Route[] among = Route.values(); // the paths left and right go through
    private Page stageFrom = Page.CARD;     // where the stage goes back to
    private boolean holding;                // the stage is for HDR check
    private SharedPreferences limits;       // time used, by screen and card or hold; outlives the app
    private final Set<Integer> refused = new HashSet<>();        // screens Android won't show a card on from here
    private int target;              // display id the cards are shown on
    private Stage stage;             // while page == STAGE
    private Presentation remote;     // holds the stage when it is on another screen
    private TextView remoteLabel;
    private View preferred;          // what A does when nothing has focus
    private final Map<Integer, String> vulkanFormats = new HashMap<>(); // by display id
    private final List<Presentation> probes = new ArrayList<>();
    private String message;          // shown once on the next page

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        results = new Results(getSharedPreferences("results", MODE_PRIVATE));
        limits = getSharedPreferences("limits", MODE_PRIVATE);
        displays = getSystemService(DisplayManager.class);
        displays.registerDisplayListener(this, null);
        root = new FrameLayout(this);
        setContentView(root);
        target = here().getDisplayId();
        if (state != null) {
            card = Card.valueOf(state.getString("card", card.name()));
            route = Route.valueOf(state.getString("route", route.name()));
            run = Run.valueOf(state.getString("run", run.name()));
            page = Page.valueOf(state.getString("page", page.name()));
            target = state.getInt("target", target);
        }
        getOnBackInvokedDispatcher().registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::back);
        WindowInsetsController bars = getWindow().getInsetsController();
        if (bars != null) {
            bars.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            bars.hide(WindowInsets.Type.systemBars());
        }
        open(page == Page.STAGE ? Page.CARD : page);
    }

    @Override protected void onSaveInstanceState(Bundle out) {
        super.onSaveInstanceState(out);
        out.putString("card", card.name());
        out.putString("route", route.name());
        out.putString("run", run.name());
        out.putString("page", page.name());
        out.putInt("target", target);
    }

    @Override protected void onPause() {
        if (isFinishing() && page == Page.STAGE) open(stageFrom); // before a new copy of the app can start
        super.onPause();
    }

    /** Buttons stay with this window, because the card's window can't take them. Unless they went to that screen some other way. */
    @Override public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (!focused && remote != null) remote.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE);
    }

    @Override protected void onStop() {
        if (page == Page.STAGE) open(stageFrom); // nothing keeps glowing in the background
        super.onStop();
    }

    @Override protected void onDestroy() {
        displays.unregisterDisplayListener(this);
        closeStage();
        closeProbes();
        super.onDestroy();
    }

    // ---- screens ----

    /** The screen this activity is on. */
    @SuppressWarnings("deprecation") // unlike getDisplay() it can't throw
    Display here() { return getWindowManager().getDefaultDisplay(); }

    private List<Display> screens() {
        List<Display> out = new ArrayList<>();
        for (Display d : displays.getDisplays()) if ((d.getFlags() & Display.FLAG_PRIVATE) == 0) out.add(d);
        return out;
    }

    private Display targetDisplay() {
        Display d = displays.getDisplay(target);
        if (d == null) {
            d = here();
            target = d.getDisplayId();
        }
        return d;
    }

    private String targetName() {
        List<Display> all = screens();
        for (int i = 0; i < all.size(); i++) if (all.get(i).getDisplayId() == target) return Facts.screenName(all, i);
        return "This screen";
    }

    @Override public void onDisplayAdded(int id) { if (page == Page.HOME) open(page); }
    @Override public void onDisplayChanged(int id) {}
    @Override public void onDisplayRemoved(int id) {
        if (id == target && page == Page.STAGE) open(stageFrom);
        else if (page != Page.STAGE) open(page);
    }

    Page page() { return page; }
    Stage stage() { return stage; }
    boolean onOtherScreen() { return remote != null; }
    Results results() { return results; }
    Presentation remoteWindow() { return remote; }
    void refuse(int display) { refused.add(display); }

    // ---- navigation ----

    private void back() {
        if (page == Page.HOME) finish();
        else open(page == Page.STAGE ? stageFrom : Page.HOME);
    }

    /** Only called if the system doesn't use the callback registered in onCreate. */
    @SuppressWarnings({"deprecation", "GestureBackNavigation"})
    @Override public void onBackPressed() { back(); }

    void open(Page next) {
        if (page == Page.STAGE) closeStage();
        closeProbes();
        page = next;
        targetDisplay();
        root.removeAllViews();
        if (next == Page.STAGE) {
            openStage();
            return;
        }
        root.setBackgroundColor(Ui.BACK);
        ScrollView scroll = new ScrollView(this);
        scroll.setFocusable(false);
        LinearLayout body = Ui.column(this);
        int side = Ui.dp(this, 28), top = Ui.dp(this, 20);
        body.setPadding(side, top, side, top);
        scroll.addView(body);
        root.addView(scroll);
        if (message != null) {
            body.addView(Ui.text(this, 14, Ui.ACCENT, message), Ui.wide(this, 0));
            message = null;
        }
        View first = next == Page.HOME ? home(body) : next == Page.CARD ? cardPage(body)
                : next == Page.COMPARE ? comparePage(body) : next == Page.CHECK ? checkPage(body) : next == Page.DETAILS ? details(body) : resultsPage(body);
        preferred = first;
        if (first != null) {
            first.setFocusedByDefault(true); // where the D-pad starts after a touch
            first.requestFocus();
        }
    }

    private boolean narrow() { return getResources().getConfiguration().screenWidthDp < 700; }

    /** Two columns side by side, or one above the other on a small screen. */
    private LinearLayout[] columns(LinearLayout body, float left, float right) {
        LinearLayout a = Ui.column(this), b = Ui.column(this);
        if (narrow()) {
            body.addView(a, Ui.wide(this, 0));
            body.addView(b, Ui.wide(this, 24));
        } else {
            LinearLayout row = Ui.row(this);
            row.setGravity(android.view.Gravity.TOP);
            row.setBaselineAligned(false);
            row.addView(a, Ui.share(this, left, 0));
            row.addView(b, Ui.share(this, right, 32));
            body.addView(row, Ui.wide(this, 0));
        }
        return new LinearLayout[] {a, b};
    }

    // ---- home ----

    private View home(LinearLayout body) {
        LinearLayout[] col = columns(body, 2, 3);
        LinearLayout left = col[0], right = col[1];
        left.addView(Ui.heading(this, 26, "HDR Lab"));
        left.addView(Ui.text(this, 15, Ui.QUIET, "Shows the same cards along five paths to the screen, so you can see which ones keep the highlights."), Ui.wide(this, 4));

        List<Display> all = screens();
        if (all.size() > 1) {
            left.addView(Ui.text(this, 14, Ui.TEXT, "Show cards on"), Ui.wide(this, 18));
            LinearLayout pick = Ui.row(this);
            for (int i = 0; i < all.size(); i++) {
                Display d = all.get(i);
                TextView b = Ui.choice(this, Facts.screenName(all, i) + "\n" + Facts.size(d), d.getDisplayId() == target, () -> {
                    target = d.getDisplayId();
                    open(Page.HOME);
                });
                pick.addView(b, Ui.share(this, 1, i == 0 ? 0 : 8));
            }
            left.addView(pick, Ui.wide(this, 6));
        }
        LinearLayout facts = Ui.column(this);
        for (String[] f : Facts.screen(targetDisplay())) addFact(facts, f[0], f[1]);
        left.addView(facts, Ui.wide(this, 14));
        TextView note = Ui.text(this, 14, Ui.QUIET, "Dim the room and set the brightness slider to about half. Do the first two cards, then Compare paths, then Results. The other cards are extra. The app never changes the slider.");
        left.addView(note, Ui.wide(this, 14));
        LinearLayout more = Ui.row(this);
        more.addView(Ui.button(this, "Results", false, () -> open(Page.RESULTS)), Ui.share(this, 1, 0));
        more.addView(Ui.button(this, "Screen details", false, () -> open(Page.DETAILS)), Ui.share(this, 1, 8));
        LinearLayout next = Ui.row(this);
        next.addView(Ui.button(this, "Compare paths", false, () -> open(Page.COMPARE)), Ui.share(this, 1, 0));
        next.addView(Ui.button(this, "HDR check", false, () -> open(Page.CHECK)), Ui.share(this, 1, 8));
        left.addView(next, Ui.wide(this, 16));
        left.addView(more, Ui.wide(this, 8));

        View first = null;
        LinearLayout line = null;
        for (Card c : Card.values()) {
            if (c.ordinal() % 3 == 0) {
                line = Ui.row(this);
                line.setBaselineAligned(false);
                right.addView(line, Ui.wide(this, c.ordinal() == 0 ? 0 : 14));
            }
            View tile = tile(c);
            line.addView(tile, Ui.share(this, 1, c.ordinal() % 3 == 0 ? 0 : 8));
            if (c == card) first = tile;
        }
        return first;
    }

    private View tile(Card c) {
        LinearLayout t = Ui.column(this);
        Ui.surface(t, 0, 10);
        int pad = Ui.dp(this, 6);
        t.setPadding(pad, pad, pad, pad);
        ImageView picture = new ImageView(this);
        picture.setImageResource(c.thumbnail);
        picture.setAdjustViewBounds(true);
        t.addView(picture, Ui.wide(this, 0));
        int done = results.count(target, run, c), of = Route.HDR.length;
        TextView name = Ui.heading(this, 15, c.title);
        name.setAccessibilityHeading(false);
        t.addView(name, Ui.wide(this, 6));
        t.addView(Ui.text(this, 13, done == of ? Ui.ACCENT : Ui.QUIET, done == 0 ? "Not answered" : done == of ? "All paths answered" : done + " of " + of + " paths answered"));
        Ui.clickable(t, () -> {
            card = c;
            route = Route.A;
            open(Page.CARD);
        });
        return t;
    }

    private void addFact(LinearLayout to, String label, String value) { addFact(to, label, value, 2.4f); }

    private void addFact(LinearLayout to, String label, String value, float weight) {
        LinearLayout row = Ui.row(this);
        row.setGravity(android.view.Gravity.TOP);
        row.addView(Ui.text(this, 14, Ui.QUIET, label), Ui.share(this, 1, 0));
        row.addView(Ui.text(this, 14, Ui.TEXT, value), Ui.share(this, weight, 8));
        to.addView(row, Ui.wide(this, 4));
    }

    // ---- one card ----

    private View cardPage(LinearLayout body) {
        LinearLayout[] col = columns(body, 2, 3);
        LinearLayout left = col[0], right = col[1];
        left.addView(Ui.heading(this, 24, card.title));
        left.addView(Ui.text(this, 16, Ui.TEXT, card.look), Ui.wide(this, 6));
        left.addView(Ui.text(this, 14, Ui.QUIET, card.reference), Ui.wide(this, 8));
        TextView show = showButton(left, "Show card", Route.values());
        String keys = "While it shows: left and right (or L1 and R1, or tap a side) switch path. Stay on each for a second, or it doesn't count as shown. B, or a tap in the middle, brings you back here."
                + (card == Card.HIGHLIGHT ? " Y, or a long press, adds a white square from an ordinary SDR layer. That layer may be as bright as the screen "
                + "gets, so a tie or a little dimmer is fine. Much dimmer means the path is decoded wrongly." : "");
        left.addView(Ui.text(this, 13, Ui.QUIET, keys), Ui.wide(this, 12));
        LinearLayout more = Ui.row(this);
        more.addView(Ui.button(this, "All cards", false, () -> open(Page.HOME)), Ui.share(this, 1, 0));
        if (card.ordinal() + 1 < Card.values().length) {
            Card next = Card.values()[card.ordinal() + 1];
            more.addView(Ui.button(this, "Next card", false, () -> {
                card = next;
                route = Route.A;
                open(Page.CARD);
            }), Ui.share(this, 1, 8));
        }
        left.addView(more, Ui.wide(this, 16));

        View focus = show;
        if (card != Card.UPRIGHT) addRunPicker(right);
        for (Question q : Question.on(card)) {
            right.addView(Ui.heading(this, 16, q.text), Ui.wide(this, right.getChildCount() == 0 ? 0 : 18));
            for (Route r : Route.HDR) {
                View b = addAnswers(right, q, r, r + "  " + r.title);
                if (b != null) focus = b;
            }
        }
        answered = null;
        return focus;
    }

    /** The button that opens the stage, or moves the app if Android insists on that. */
    private TextView showButton(LinearLayout to, String what, Route... among) {
        boolean move = refused.contains(target) && target != here().getDisplayId();
        if (move)
            to.addView(Ui.text(this, 14, Ui.ACCENT, "Android won't show a card on the " + lower(targetName()) + " while the app is on the other one. Move the app there first."), Ui.wide(this, 12));
        TextView b = Ui.button(this, move ? "Move the app to the " + lower(targetName()) : what + " on " + lower(targetName()), true, () -> {
            if (move) moveTo(target);
            else openStage(false, among);
        });
        to.addView(b, Ui.wide(this, move ? 8 : 18));
        return b;
    }

    private void addRunPicker(LinearLayout to) {
        LinearLayout pick = Ui.row(this);
        for (Run r : Run.values())
            pick.addView(Ui.choice(this, r.title + "\n" + r.slider, r == run, () -> {
                run = r;
                open(page);
            }), Ui.share(this, 1, r.ordinal() * 8));
        to.addView(pick, Ui.wide(this, 0));
        int low = Facts.level(results.slider(target, Run.LOW)), high = Facts.level(results.slider(target, Run.HIGH));
        String note = low >= 0 && high >= 0 && high <= low ? "The slider was no higher in the high run than in the low run. Set it yourself, then show the card again."
                : run == Run.LOW ? "The low run decides the result. Set the slider yourself first." : "The high run is extra, for the report. Raise the slider yourself first.";
        to.addView(Ui.text(this, 13, Ui.QUIET, note), Ui.wide(this, 6));
    }

    /** One line: the path, and its answers or why there are none. Returns the button that was just pressed, if it is here. */
    private View addAnswers(LinearLayout to, Question q, Route r, String name) {
        LinearLayout line = Ui.row(this);
        line.addView(Ui.text(this, 14, Ui.TEXT, name), Ui.share(this, 2, 0));
        View pressed = null;
        if (results.canAnswer(target, run, q, r)) {
            LinearLayout answers = Ui.row(this);
            Answer now = results.get(target, run, q, r);
            for (Answer a : Answer.values()) {
                if (q.label(a) == null) continue;
                TextView b = Ui.choice(this, q.label(a), a == now, () -> {
                    results.set(target, run, q, r, a);
                    route = r;
                    asked = q;
                    answered = a;
                    open(page);
                });
                b.setContentDescription(name + ": " + q.label(a));
                answers.addView(b, Ui.share(this, 1, answers.getChildCount() == 0 ? 0 : 6));
                if (q == asked && r == route && a == answered) pressed = b;
            }
            line.addView(answers, Ui.share(this, 5, 8));
        } else {
            String why = results.failure(target, q.card, r);
            TextView t = Ui.text(this, 13, Ui.QUIET, why != null ? "Couldn't be shown (" + why + ")" : q == Question.LAYER ? "Show this path with Y pressed first"
                    : q == Question.COMPARE ? "Show both paths first"
                    : q.needsReference && !results.referenceShown(target, run, q) ? "Show this path and E, the SDR reference, first" : "Show this path first");
            t.setMinHeight(Ui.dp(this, 32));
            t.setGravity(android.view.Gravity.CENTER_VERTICAL);
            line.addView(t, Ui.share(this, 5, 8));
        }
        to.addView(line, Ui.wide(this, 6));
        return pressed;
    }

    private Question asked; // with answered, keeps gamepad focus in place after answering
    private Answer answered;

    private static String lower(String s) { return Character.toLowerCase(s.charAt(0)) + s.substring(1); }

    // ---- comparing two paths ----

    private View comparePage(LinearLayout body) {
        card = Card.HIGHLIGHT;
        LinearLayout[] col = columns(body, 2, 3);
        LinearLayout left = col[0], right = col[1];
        left.addView(Ui.heading(this, 24, "Compare paths"));
        left.addView(Ui.text(this, 16, Ui.TEXT, "\u201cBetter\u201d means the left square stands out more from the white one beside it. The whole picture may well be darker."), Ui.wide(this, 6));
        left.addView(Ui.text(this, 14, Ui.QUIET, "C against A decides between stock and patched Moonlight. D against C shows what turning the picture costs, because nothing else differs."), Ui.wide(this, 8));
        left.addView(Ui.text(this, 13, Ui.QUIET, "Left and right switch between the two. B brings you back here."), Ui.wide(this, 12));
        left.addView(Ui.button(this, "All cards", false, () -> open(Page.HOME)), Ui.wide(this, 16));
        addRunPicker(right);
        View focus = null;
        for (Route[] pair : new Route[][] {{Route.A, Route.C}, {Route.C, Route.D}}) {
            Route r = pair[1];
            right.addView(Ui.heading(this, 16, "Next to " + pair[0] + ", path " + r + " looks\u2026"), Ui.wide(this, 18));
            View show = showButton(right, "Show " + pair[0] + " and " + r, pair);
            View b = addAnswers(right, Question.COMPARE, r, r + "  " + r.title);
            if (focus == null) focus = show;
            if (b != null) focus = b;
        }
        answered = null;
        return focus;
    }

    // ---- HDR check ----

    private View checkPage(LinearLayout body) {
        LinearLayout[] col = columns(body, 1, 1);
        LinearLayout left = col[0], right = col[1];
        left.addView(Ui.heading(this, 24, "HDR check"));
        left.addView(Ui.text(this, 15, Ui.TEXT, "A separate tool for your computer. Over a USB cable it reads what Android did with the picture, which eyes can't tell. "
                + "It needs no root and changes nothing on the handheld."), Ui.wide(this, 6));
        left.addView(Ui.text(this, 14, Ui.QUIET, "1.  Get it from the project's tools/hdrcheck folder. Its README explains USB debugging.\n"
                + "2.  Set Android's screen timeout to 1 minute or more, or the screen turns off too soon.\n"
                + "3.  Start the tool and do its first step. It then lists numbers.\n"
                + "4.  Type the number of a path on the computer and press Enter.\n"
                + "5.  Hold that path here, then press Enter on the computer straight away. Leave it up until the computer says Done, then press B or tap the middle of the screen to leave.\n"
                + "6.  Repeat 4 and 5 for the next path. Type 0 to finish. Share its report.txt with the report from this app."), Ui.wide(this, 10));
        left.addView(Ui.button(this, "All cards", false, () -> open(Page.HOME)), Ui.wide(this, 16));
        right.addView(Ui.heading(this, 16, "Hold for HDR check"));
        right.addView(Ui.text(this, 14, Ui.QUIET, "Keeps the ramp card, which is no brighter than SDR white, up for 60 seconds on " + lower(targetName()) + ". Then it goes black."), Ui.wide(this, 2));
        View first = null;
        for (Route r : Route.HDR) {
            TextView b = showHold(right, r);
            right.addView(Ui.text(this, 13, Ui.QUIET, "On the computer: " + (r.ordinal() + 1) + ", \u201c" + r.checkLabel + "\u201d"), Ui.wide(this, 2));
            if (first == null || r == route) first = b;
        }
        return first;
    }

    private TextView showHold(LinearLayout to, Route r) {
        if (refused.contains(target) && target != here().getDisplayId()) return showButton(to, "");
        TextView b = Ui.button(this, "Hold " + r + ", " + r.title, false, () -> {
            route = r;
            openStage(true, r);
        });
        to.addView(b, Ui.wide(this, 10));
        return b;
    }

    // ---- details ----

    private View details(LinearLayout body) {
        LinearLayout[] col = columns(body, 1, 1);
        LinearLayout left = col[0], right = col[1];
        left.addView(Ui.heading(this, 24, "Screen details"));
        left.addView(Ui.text(this, 14, Ui.QUIET, Facts.device() + ". " + Facts.system()), Ui.wide(this, 4));
        List<Display> all = screens();
        for (int i = 0; i < all.size(); i++) {
            Display d = all.get(i);
            left.addView(Ui.heading(this, 16, Facts.screenName(all, i) + (d.getDisplayId() == here().getDisplayId() ? ", showing this app" : "")), Ui.wide(this, 16));
            for (String[] f : Facts.screen(d)) addFact(left, f[0], f[1]);
            if (d.getDisplayId() != here().getDisplayId())
                left.addView(Ui.button(this, "Move the app here", false, () -> moveTo(d.getDisplayId())), Ui.wide(this, 8));
        }
        TextView done = Ui.button(this, "Back", false, () -> open(Page.HOME));
        left.addView(done, Ui.wide(this, 18));

        right.addView(Ui.heading(this, 16, "HDR video decoders"));
        List<String> decoders = Facts.hdrDecoders();
        if (decoders.isEmpty()) right.addView(Ui.text(this, 14, Ui.TEXT, "None"), Ui.wide(this, 4));
        for (String d : decoders) right.addView(Ui.text(this, 14, Ui.TEXT, d), Ui.wide(this, 4));
        right.addView(Ui.heading(this, 16, "Vulkan window formats"), Ui.wide(this, 18));
        right.addView(Ui.text(this, 13, Ui.QUIET, "Android 13 is expected to leave out HDR10 here even when the screen can show it."), Ui.wide(this, 2));
        for (int i = 0; i < all.size(); i++) {
            Display d = all.get(i);
            if (all.size() > 1) right.addView(Ui.text(this, 14, Ui.QUIET, Facts.screenName(all, i)), Ui.wide(this, 8));
            TextView formats = Ui.text(this, 14, Ui.TEXT, "Asking\u2026");
            right.addView(formats, Ui.wide(this, 4));
            probe(d, right, formats);
        }
        return done;
    }

    /** Vulkan answers for a real window only, so borrow a tiny black one on the screen in question. */
    private void probe(Display d, ViewGroup here, TextView out) {
        int id = d.getDisplayId();
        Presentation other = null;
        ViewGroup host = here;
        if (id != here().getDisplayId()) {
            other = new Presentation(this, d, R.style.HdrLab);
            host = new FrameLayout(other.getContext());
            other.setContentView(host);
            other.getWindow().addFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE);
        }
        SurfaceView window = new SurfaceView(host.getContext());
        window.getHolder().addCallback(new SurfaceHolder.Callback() {
            @Override public void surfaceCreated(SurfaceHolder holder) {
                String text;
                try {
                    text = HdrPresent.surfaceFormats(holder.getSurface());
                } catch (LinkageError e) {
                    text = "Not available on this device";
                }
                vulkanFormats.put(id, text);
                out.setText(text);
            }
            @Override public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {}
            @Override public void surfaceDestroyed(SurfaceHolder holder) {}
        });
        host.addView(window, new ViewGroup.LayoutParams(2, 2));
        if (other == null) return;
        try {
            other.show();
            probes.add(other);
        } catch (WindowManager.InvalidDisplayException e) {
            out.setText("Android doesn't allow apps on that screen");
        }
    }

    private void closeProbes() {
        for (Presentation p : probes) p.dismiss();
        probes.clear();
    }

    private void moveTo(int display) {
        Intent intent = new Intent(this, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
        try {
            startActivity(intent, ActivityOptions.makeBasic().setLaunchDisplayId(display).toBundle());
        } catch (SecurityException | IllegalArgumentException e) {
            message = refused.contains(display) ? "Android won't move the app there either. Close HDR Lab and open it from the home screen on that screen."
                    : "Android doesn't allow apps on that screen. You can still show cards on it from here.";
            open(Page.HOME);
        }
    }

    // ---- results ----

    private String report() { return Report.build(this, screens(), results, vulkanFormats); }

    private View resultsPage(LinearLayout body) {
        LinearLayout[] col = columns(body, 1, 1);
        LinearLayout left = col[0], right = col[1];
        left.addView(Ui.heading(this, 24, "Results"));
        List<Display> all = screens();
        for (int i = 0; i < all.size(); i++) {
            int id = all.get(i).getDisplayId();
            left.addView(Ui.heading(this, 16, Facts.screenName(all, i)), Ui.wide(this, 16));
            for (Route r : Route.HDR) addFact(left, r + "  " + r.title, results.verdict(id, Run.LOW, r).text(), 1.2f);
            left.addView(Ui.text(this, 15, Ui.TEXT, results.advice(id)), Ui.wide(this, 8));
            StringBuilder high = new StringBuilder();
            for (Route r : Route.HDR)
                if (results.get(id, Run.HIGH, Question.HIGHLIGHT, r) != null || results.get(id, Run.HIGH, Question.STEPS, r) != null)
                    high.append(high.length() == 0 ? "" : ". ").append(r).append(" ").append(lower(results.verdict(id, Run.HIGH, r).text()));
            if (high.length() > 0) left.addView(Ui.text(this, 13, Ui.QUIET, "In the high run: " + high + "."), Ui.wide(this, 6));
        }
        left.addView(Ui.text(this, 13, Ui.QUIET, "Decided from the low run. It is what your eyes saw, not proof of HDR: a good conversion to SDR can look the same."), Ui.wide(this, 14));
        left.addView(Ui.button(this, "What is HDR check?", false, () -> open(Page.CHECK)), Ui.wide(this, 8));
        TextView save = Ui.button(this, "Save report", true, this::saveReport);
        left.addView(save, Ui.wide(this, 16));
        LinearLayout row = Ui.row(this);
        row.addView(Ui.button(this, "Share", false, this::shareReport), Ui.share(this, 1, 0));
        row.addView(Ui.button(this, "Clear answers", false, () -> new android.app.AlertDialog.Builder(this)
                .setMessage("Clear all answers on every screen?")
                .setPositiveButton("Clear", (d, w) -> { results.clear(); open(Page.RESULTS); })
                .setNegativeButton("Keep", null).show()), Ui.share(this, 1, 8));
        left.addView(row, Ui.wide(this, 8));
        left.addView(Ui.button(this, "Back", false, () -> open(Page.HOME)), Ui.wide(this, 8));

        right.addView(Ui.heading(this, 16, "What the report says"));
        right.addView(Ui.text(this, 13, Ui.QUIET, "It holds the model, Android build, screen facts and your answers. No names, accounts or serial numbers."), Ui.wide(this, 2));
        TextView text = Ui.text(this, 12, Ui.QUIET, report());
        text.setTypeface(android.graphics.Typeface.MONOSPACE);
        right.addView(text, Ui.wide(this, 10));
        return save;
    }

    private void saveReport() {
        Intent i = new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("text/plain")
                .putExtra(Intent.EXTRA_TITLE, "hdrlab-report.txt");
        try {
            startActivityForResult(i, SAVE_REPORT);
        } catch (ActivityNotFoundException e) {
            message = "This device has no file picker. Use Share instead.";
            open(Page.RESULTS);
        }
    }

    @Override protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (request != SAVE_REPORT || result != RESULT_OK || data == null || data.getData() == null) return;
        Uri uri = data.getData();
        try (OutputStream out = getContentResolver().openOutputStream(uri, "wt")) {
            if (out == null) throw new IOException("the file could not be opened");
            out.write(report().getBytes(StandardCharsets.UTF_8));
            message = "Report saved.";
        } catch (IOException | SecurityException e) {
            message = "The report was not saved: " + e.getMessage();
        }
        open(Page.RESULTS);
    }

    private void shareReport() {
        startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, report()), null));
    }

    // ---- the stage ----

    /** Opens the stage from this page. With hold, one path stays up for HDR check. */
    private void openStage(boolean hold, Route... among) {
        this.among = among;
        if (!java.util.Arrays.asList(among).contains(route)) route = among[0];
        stageFrom = page;
        holding = hold;
        open(Page.STAGE);
    }

    private Budget budget() {
        String key = target + "." + (holding ? "hold" : card.id);
        Budget.Store store = new Budget.Store() {
            @Override public String load() { return limits.getString(key, null); }
            @Override public void save(String state) { limits.edit().putString(key, state).apply(); }
        };
        int boot = Settings.Global.getInt(getContentResolver(), Settings.Global.BOOT_COUNT, 0);
        return holding ? Stage.holdBudget(boot, store) : Stage.cardBudget(boot, store);
    }

    private void openStage() {
        Display d = targetDisplay();
        root.setBackgroundColor(android.graphics.Color.BLACK);
        if (d.getDisplayId() == here().getDisplayId()) {
            stage = new Stage(this, this, budget(), holding);
            root.addView(stage);
        } else {
            Presentation p = new Presentation(this, d, R.style.HdrLab);
            stage = new Stage(p.getContext(), this, budget(), holding);
            p.setContentView(stage, new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
            // Touching it leaves the buttons with the app. If they end up on that screen all the same
            // (see onWindowFocusChanged), it answers to them too.
            p.getWindow().addFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE);
            p.setOnKeyListener((dialog, code, event) -> stageKey(event));
            p.setOnCancelListener(dialog -> { if (remote == p) back(); }); // the system's own Back
            try {
                p.show();
            } catch (WindowManager.InvalidDisplayException e) {
                stage = null;
                refused.add(target);
                open(stageFrom); // which now offers to move the app instead
                return;
            }
            WindowInsetsController bars = p.getWindow().getInsetsController();
            if (bars != null) bars.hide(WindowInsets.Type.systemBars());
            stage.setOnTouchListener(this::stageTouch);
            remote = p;
            remoteLabel = Ui.text(this, 16, Ui.QUIET);
            remoteLabel.setGravity(android.view.Gravity.CENTER);
            root.addView(remoteLabel, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        }
        root.setOnTouchListener(this::stageTouch);
        play(route);
    }

    private void closeStage() {
        root.setOnTouchListener(null);
        root.setClickable(false);
        if (stage != null) stage.clear();
        stage = null;
        remoteLabel = null;
        if (remote != null) remote.dismiss();
        remote = null;
    }

    private void play(Route r) {
        route = r;
        shownSlider = Facts.slider(this);
        stage.show(card, r);
        if (remoteLabel != null) remoteLabel.setText(targetName() + "\n" + r + "  " + r.title + (holding ? "\n\nB, or a tap in the middle, brings you back." : "\n\nLeft and right switch path. B brings you back."));
    }

    private String shownSlider = "not readable"; // when the card on the stage was started

    /** Left and right. */
    private void step(int by) { if (!holding) play(route.step(by, among)); }

    /** A, or a tap in the middle. A hold lasts for one press only, so it never starts again from here. */
    private void middle() {
        if (stage.resting()) return; // the card is about to come back by itself
        if (stage.showing() || holding) back();
        else play(route);
    }

    @Override public void onNote(Card c, Route r, boolean withSdr, String note, boolean failed) {
        results.setNote(target, r, note);
        if (holding) return;
        if (failed) results.failed(target, c, r, note.startsWith("failed: ") ? note.substring(8) : note);
        else results.shown(target, run, c, r, withSdr, shownSlider);
    }

    @Override public void onTimeUp() { if (remoteLabel != null) remoteLabel.setText(holding ? R.string.hold_over : R.string.time_up); }

    private float downX;
    private boolean longPress;
    private final Runnable onLongPress = () -> {
        longPress = true;
        if (stage != null) stage.toggleSdrWhite();
    };

    private boolean stageTouch(View v, MotionEvent e) {
        if (stage == null) return false;
        int action = e.getActionMasked();
        if (action == MotionEvent.ACTION_DOWN) {
            downX = e.getX();
            longPress = false;
            root.postDelayed(onLongPress, android.view.ViewConfiguration.getLongPressTimeout());
        } else if (action == MotionEvent.ACTION_UP || action == MotionEvent.ACTION_CANCEL) {
            root.removeCallbacks(onLongPress);
            if (longPress || action == MotionEvent.ACTION_CANCEL) return true;
            v.performClick();
            float third = v.getWidth() / 3f;
            if (downX < third) step(-1);
            else if (downX > 2 * third) step(1);
            else middle();
        }
        return true;
    }

    @Override public boolean dispatchKeyEvent(KeyEvent e) {
        int k = e.getKeyCode();
        boolean press = e.getAction() == KeyEvent.ACTION_DOWN && e.getRepeatCount() == 0;
        if (page == Page.STAGE && stage != null) {
            if (stageKey(e)) return true;
        } else if (k == KeyEvent.KEYCODE_BUTTON_B) {
            if (press) back();
            return true;
        } else if (k == KeyEvent.KEYCODE_BUTTON_A) {
            View v = getCurrentFocus() != null ? getCurrentFocus() : preferred; // no focus after a touch
            if (press && v != null) v.performClick();
            return true;
        }
        return super.dispatchKeyEvent(e);
    }

    /** Buttons while a card is up, from either screen's window. False if the button isn't for us. */
    private boolean stageKey(KeyEvent e) {
        if (stage == null) return false;
        boolean press = e.getAction() == KeyEvent.ACTION_DOWN && e.getRepeatCount() == 0;
        switch (e.getKeyCode()) {
            case KeyEvent.KEYCODE_BUTTON_B -> { if (press) back(); }
            case KeyEvent.KEYCODE_DPAD_LEFT, KeyEvent.KEYCODE_BUTTON_L1 -> { if (press) step(-1); }
            case KeyEvent.KEYCODE_DPAD_RIGHT, KeyEvent.KEYCODE_BUTTON_R1 -> { if (press) step(1); }
            case KeyEvent.KEYCODE_BUTTON_A, KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER, KeyEvent.KEYCODE_SPACE -> { if (press) middle(); }
            case KeyEvent.KEYCODE_BUTTON_Y, KeyEvent.KEYCODE_Y -> { if (press) stage.toggleSdrWhite(); }
            default -> { return false; }
        }
        return true;
    }
}
