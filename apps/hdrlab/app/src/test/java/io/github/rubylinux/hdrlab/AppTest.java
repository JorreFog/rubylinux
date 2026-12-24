package io.github.rubylinux.hdrlab;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.view.KeyEvent;
import android.view.SurfaceView;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowManager;
import android.widget.TextView;
import java.io.File;
import java.io.FileOutputStream;
import java.time.Duration;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CountDownLatch;
import org.junit.Assume;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.annotation.Config;
import org.robolectric.annotation.GraphicsMode;
import org.robolectric.shadows.ShadowDisplayManager;
import org.robolectric.shadows.ShadowLooper;

/**
 * Drives the app with gamepad keys on the JVM. No codec, GPU or HDR here: those need a device.
 * Set the environment variable SCREENS to a directory to save a picture of each page.
 */
@RunWith(RobolectricTestRunner.class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = 33, qualifiers = "w960dp-h540dp-land-xhdpi")
public class AppTest {
    private ActivityController<MainActivity> controller;
    private MainActivity app;

    @Before public void start() {
        controller = Robolectric.buildActivity(MainActivity.class).setup();
        app = controller.get();
        idle(0);
    }

    private static void idle(long ms) { ShadowLooper.shadowMainLooper().idleFor(Duration.ofMillis(ms)); }

    private void press(int key) {
        app.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, key));
        app.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_UP, key));
        idle(20);
    }

    private void picture(String name) throws Exception {
        String dir = System.getenv("SCREENS");
        if (dir == null) return;
        View v = app.getWindow().getDecorView();
        Bitmap b = Bitmap.createBitmap(v.getWidth(), v.getHeight(), Bitmap.Config.ARGB_8888);
        v.draw(new Canvas(b));
        try (FileOutputStream out = new FileOutputStream(new File(dir, name + ".png"))) { b.compress(Bitmap.CompressFormat.PNG, 100, out); }
    }

    @Test public void gamepadWalksThroughEverything() throws Exception {
        assertEquals(MainActivity.Page.HOME, app.page());
        picture("home"); // starts in touch mode with nothing focused; A must work all the same
        press(KeyEvent.KEYCODE_BUTTON_A);
        assertEquals(MainActivity.Page.CARD, app.page());
        picture("card");
        press(KeyEvent.KEYCODE_BUTTON_A);
        assertEquals(MainActivity.Page.STAGE, app.page());
        assertTrue(app.stage().showing());
        picture("stage");
        assertEquals(Route.A, app.stage().route());
        press(KeyEvent.KEYCODE_BUTTON_R1);
        assertEquals(Route.B, app.stage().route());
        press(KeyEvent.KEYCODE_DPAD_LEFT);
        press(KeyEvent.KEYCODE_BUTTON_L1);
        assertEquals(Route.E, app.stage().route());
        press(KeyEvent.KEYCODE_BUTTON_Y);
        idle(600);
        picture("stage_sdr_layer");
        SurfaceView beside = (SurfaceView) app.stage().getChildAt(0);
        assertEquals(1536, beside.getWidth());
        assertEquals(864, beside.getHeight());
        idle(600);
        press(KeyEvent.KEYCODE_BUTTON_Y);
        idle(600);
        assertEquals("full screen again, like a stream", 1920, app.stage().getChildAt(0).getWidth());
        press(KeyEvent.KEYCODE_BUTTON_B);
        assertEquals(MainActivity.Page.CARD, app.page());
        press(KeyEvent.KEYCODE_BUTTON_B);
        assertEquals(MainActivity.Page.HOME, app.page());
        app.open(MainActivity.Page.DETAILS);
        idle(20);
        picture("details");
    }

    /** Runs time forward in small steps, doing something at each, and adds up how long a card was lit. */
    private long litDuring(long ms, long step, Runnable each) {
        long lit = 0;
        for (long t = 0; t < ms; t += step) {
            each.run();
            for (long u = 0; u < step; u += 50) {
                idle(50);
                if (app.stage() != null && app.stage().lit()) lit += 50;
            }
        }
        return lit;
    }

    private Stage stage() {
        app.open(MainActivity.Page.STAGE);
        idle(20);
        return app.stage();
    }

    @Test public void cardGoesBlackAfterEightSecondsAndRests() throws Exception {
        Stage stage = stage();
        idle(7_900);
        assertTrue(stage.lit());
        idle(200);
        assertFalse(stage.showing());
        picture("time_up");
        press(KeyEvent.KEYCODE_BUTTON_A);
        assertTrue(stage.resting());
        assertFalse(stage.lit());
        picture("resting");
        press(KeyEvent.KEYCODE_BUTTON_A); // must not leave the page or start early
        assertEquals(MainActivity.Page.STAGE, app.page());
        idle(4_500);
        assertFalse("still black after 4.5 s", stage.lit());
        idle(600);
        assertTrue("comes back by itself after 5 s", stage.lit());
        idle(8_100);
        assertFalse(stage.lit());
    }

    @Test public void switchingAndYDontBuyTime() {
        Stage stage = stage();
        int[] n = {0};
        long lit = litDuring(8_100, 700, () -> press(n[0]++ % 2 == 0 ? KeyEvent.KEYCODE_BUTTON_R1 : KeyEvent.KEYCODE_BUTTON_Y));
        assertTrue("lit " + lit, lit <= 8_000);
        assertFalse(stage.lit());
        lit = litDuring(26_000, 700, () -> press(KeyEvent.KEYCODE_BUTTON_R1));
        assertTrue("two more rounds at most, was " + lit, lit <= 16_000);
    }

    @Test public void leavingAndComingBackDoesntBuyTime() {
        stage();
        idle(5_000);
        press(KeyEvent.KEYCODE_BUTTON_B);
        idle(1_000);
        Stage again = stage();
        assertTrue(again.lit());
        idle(3_100);
        assertFalse(again.lit());
    }

    @Test public void relaunchingDoesntBuyTime() {
        stage();
        idle(8_100);
        app.finish();
        controller.pause().stop().destroy();
        idle(100);
        start();
        assertFalse(stage().lit());
        assertTrue(app.stage().resting());
        idle(5_000);
        assertTrue(app.stage().lit());
    }

    @Test public void recreatingDoesntBuyTime() {
        stage();
        idle(7_000);
        controller.recreate();
        app = controller.get();
        idle(100);
        assertTrue(stage().lit());
        idle(1_100);
        assertFalse(app.stage().lit());
    }

    @Test public void relaunchingDoesntBuyASecondHold() {
        app.open(MainActivity.Page.CHECK);
        find(app.getWindow().getDecorView(), "Hold A").performClick();
        idle(60_100);
        app.finish();
        controller.pause().stop().destroy();
        start();
        app.open(MainActivity.Page.CHECK);
        find(app.getWindow().getDecorView(), "Hold A").performClick();
        idle(20);
        assertTrue(app.stage().resting());
    }

    /** The page and the computer tool must use the same words and numbers. */
    @Test public void holdLabelsMatchHdrCheck() throws Exception {
        File tool = new File("../../../tools/hdrcheck/hdrcheck_lib/capture.py");
        Assume.assumeTrue(tool.exists());
        String text = java.nio.file.Files.readString(tool.toPath());
        int at = text.indexOf("LABELS = (");
        for (Route r : Route.HDR) {
            int next = text.indexOf('"', at) + 1;
            at = text.indexOf('"', next) + 1;
            assertEquals(r.checkLabel, text.substring(next, at - 1));
        }
    }

    @Test public void switchesAtMostTwiceASecond() {
        Stage stage = stage();
        View[] last = {null};
        int[] pictures = {0};
        for (int i = 0; i < 60; i++) { // 3 seconds of hammering
            app.dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BUTTON_R1));
            idle(50);
            View now = stage.lit() ? stage.getChildAt(0) : null;
            if (now != null && now != last[0]) pictures[0]++;
            if (now != null) last[0] = now;
        }
        assertTrue("" + pictures[0], pictures[0] <= 7);
        idle(600);
        assertTrue("the last press wins in the end", stage.lit());
    }

    @Test public void holdForHdrCheck() throws Exception {
        app.open(MainActivity.Page.CHECK);
        idle(20);
        picture("hdr_check");
        TextView hold = find(app.getWindow().getDecorView(), "Hold C");
        hold.performClick();
        idle(20);
        Stage stage = app.stage();
        assertEquals("only the ramp may be held", Card.RAMP, stage.card());
        assertEquals(Route.C, stage.route());
        press(KeyEvent.KEYCODE_BUTTON_R1); // nothing but B does anything
        press(KeyEvent.KEYCODE_BUTTON_Y);
        assertEquals(Route.C, stage.route());
        long lit = litDuring(120_000, 1_000, () -> {});
        assertTrue("lit " + lit, lit >= 59_000 && lit <= 60_000);
        press(KeyEvent.KEYCODE_BUTTON_A);
        assertEquals("once per press", MainActivity.Page.CHECK, app.page());
        Stage wrong = new Stage(app, app, Stage.holdBudget(0, new Budget.Store() {
            @Override public String load() { return null; }
            @Override public void save(String state) {}
        }), true);
        wrong.show(Card.STEPS, Route.A);
        assertEquals(Card.RAMP, wrong.card());
        wrong.clear();
    }

    /** The handler's clock can be a moment ahead of the budget's. */
    @Test public void startingAMomentTooEarlyWaitsInstead() {
        String[] state = {null};
        Budget b = Stage.cardBudget(0, new Budget.Store() {
            @Override public String load() { return state[0]; }
            @Override public void save(String s) { state[0] = s; }
        });
        long now = android.os.SystemClock.elapsedRealtime();
        b.start(now - 8_000);
        b.stop(now);
        Stage stage = new Stage(app, app, b, false);
        stage.show(Card.RAMP, Route.A);
        state[0] = "0 8000 false " + (now + 3); // went dark 3 ms later than the timer was set for
        idle(5_001);
        assertFalse(stage.lit());
        assertTrue(stage.resting());
        idle(5);
        assertTrue(stage.lit());
        idle(7_900);
        assertTrue("with its full time", stage.lit());
        stage.clear();
    }

    @Test public void tapInTheMiddleLeavesAHold() {
        app.open(MainActivity.Page.CHECK);
        find(app.getWindow().getDecorView(), "Hold A").performClick();
        idle(20);
        View root = ((ViewGroup) app.findViewById(android.R.id.content)).getChildAt(0);
        for (int action : new int[] {android.view.MotionEvent.ACTION_DOWN, android.view.MotionEvent.ACTION_UP})
            root.dispatchTouchEvent(android.view.MotionEvent.obtain(0, 0, action, root.getWidth() / 2f, root.getHeight() / 2f, 0));
        idle(20);
        assertEquals(MainActivity.Page.CHECK, app.page());
    }

    @Test public void secondHoldRestsFirstThenGetsItsFullTime() {
        app.open(MainActivity.Page.CHECK);
        find(app.getWindow().getDecorView(), "Hold A").performClick();
        idle(30_000);
        press(KeyEvent.KEYCODE_BUTTON_B);
        assertEquals(MainActivity.Page.CHECK, app.page());
        find(app.getWindow().getDecorView(), "Hold B").performClick();
        idle(20);
        assertTrue(app.stage().resting());
        idle(10_000);
        long lit = litDuring(70_000, 1_000, () -> {});
        assertTrue("lit " + lit, lit >= 59_000 && lit <= 60_000);
    }

    /** A decoder or driver that never returns must not freeze the app. */
    @Test(timeout = 20_000) public void hungPlayerIsLeftBehind() throws Exception {
        CountDownLatch release = new CountDownLatch(1);
        Player hung = new Player(app, null, Card.RAMP, Route.A, (n, f) -> {}) {
            @Override public void run() {
                while (release.getCount() > 0) try { release.await(); } catch (InterruptedException e) { /* deaf */ }
            }
        };
        hung.start();
        long start = System.nanoTime();
        assertFalse(hung.finish());
        assertTrue((System.nanoTime() - start) / 1_000_000 < 3 * Player.STOP_MS);
        release.countDown();
        hung.join();
        assertTrue(hung.finish());
    }

    @Test public void leavesScreenAndBrightnessAlone() {
        app.open(MainActivity.Page.STAGE);
        idle(20);
        WindowManager.LayoutParams p = app.getWindow().getAttributes();
        assertEquals(0, p.flags & WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        assertEquals(WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE, p.screenBrightness, 0);
        assertFalse(app.stage().getKeepScreenOn());
        controller.pause().stop();
        assertEquals("nothing stays lit in the background", MainActivity.Page.CARD, app.page());
    }

    /** Says that a path was shown and answers all its deciding questions. */
    private void answer(Run run, Route route, Answer highlight, Answer layer, Answer steps, Answer top, String slider) {
        Results r = app.results();
        int id = app.here().getDisplayId();
        r.shown(id, run, Card.HIGHLIGHT, route, false, slider);
        r.shown(id, run, Card.HIGHLIGHT, route, true, slider);
        r.shown(id, run, Card.STEPS, route, false, slider);
        r.shown(id, run, Card.STEPS, Route.E, false, slider);
        assertTrue(r.set(id, run, Question.HIGHLIGHT, route, highlight) && r.set(id, run, Question.LAYER, route, layer)
                && r.set(id, run, Question.STEPS, route, steps) && r.set(id, run, Question.TOP, route, top));
    }

    @Test public void answersAndReport() throws Exception {
        Results r = app.results();
        int id = app.here().getDisplayId();
        answer(Run.LOW, Route.A, Answer.SAME, Answer.MORE, Answer.SAME, Answer.MORE, "90 of 255");
        answer(Run.LOW, Route.C, Answer.MORE, Answer.SAME, Answer.MORE, Answer.MORE, "90 of 255");
        answer(Run.HIGH, Route.C, Answer.SAME, Answer.MORE, Answer.SAME, Answer.MORE, "240 of 255");
        r.failed(id, Card.HIGHLIGHT, Route.D, "no 10-bit format");
        app.open(MainActivity.Page.CARD);
        idle(20);
        picture("card_answered");
        app.open(MainActivity.Page.COMPARE);
        idle(20);
        picture("compare");
        app.open(MainActivity.Page.RESULTS);
        idle(20);
        picture("results");
        String text = Report.build(app, List.of(app.here()), r, Map.of(id, "RGBA 10-bit, sRGB"));
        assertTrue(text, text.contains("C  Pre-rotated HDR10: Highlights kept"));
        assertTrue(text, text.contains("A  1080p video: Highlights lost"));
        assertTrue("the high run doesn't change the advice", text.contains("Next step, from the low run: " + Advice.PATCHED));
        assertTrue(text, text.contains("The same  (slider 240 of 255)"));
        assertTrue(text, text.contains("no 10-bit format"));
        assertTrue(text, text.contains("RGBA 10-bit, sRGB"));
        for (String no : new String[] {"confirm", "consistent with"}) assertFalse(text, text.toLowerCase().contains(no));
        assertFalse("display names can be personal", text.contains(app.here().getName()));
        assertFalse(text, text.contains("null"));
    }

    @Test public void onlyWhatWasShownCanBeAnswered() throws Exception {
        Results r = app.results();
        int id = app.here().getDisplayId();
        assertFalse(r.set(id, Run.LOW, Question.HIGHLIGHT, Route.A, Answer.MORE));
        press(KeyEvent.KEYCODE_BUTTON_A);
        assertNull("no answers offered yet", find(app.getWindow().getDecorView(), "Brighter"));
        press(KeyEvent.KEYCODE_BUTTON_A);
        app.onNote(Card.HIGHLIGHT, Route.A, false, "fine", false); // what the player says after ten frames
        press(KeyEvent.KEYCODE_BUTTON_B);
        TextView brighter = find(app.getWindow().getDecorView(), "Brighter");
        brighter.performClick();
        assertEquals(Answer.MORE, r.get(id, Run.LOW, Question.HIGHLIGHT, Route.A));
        find(app.getWindow().getDecorView(), "Brighter").performClick();
        assertEquals("a second tap keeps it", Answer.MORE, r.get(id, Run.LOW, Question.HIGHLIGHT, Route.A));
        assertNull("runs are separate", r.get(id, Run.HIGH, Question.HIGHLIGHT, Route.A));
        assertFalse("Y wasn't used", r.canAnswer(id, Run.LOW, Question.LAYER, Route.A));
        assertFalse("A wasn't shown next to C", r.canAnswer(id, Run.LOW, Question.COMPARE, Route.C));
        app.onNote(Card.STEPS, Route.A, false, "fine", false);
        assertFalse("nothing to compare with yet", r.canAnswer(id, Run.LOW, Question.STEPS, Route.A));
        assertTrue(r.canAnswer(id, Run.LOW, Question.TOP, Route.A));
        app.onNote(Card.STEPS, Route.E, false, "fine", false);
        assertTrue(r.canAnswer(id, Run.LOW, Question.STEPS, Route.A));
        app.onNote(Card.HIGHLIGHT, Route.A, false, "failed: decoder gone", true);
        assertFalse(r.canAnswer(id, Run.LOW, Question.HIGHLIGHT, Route.A));
        assertNull("a failed path has no answer", r.get(id, Run.LOW, Question.HIGHLIGHT, Route.A));
    }

    @Test public void comparingSwitchesBetweenTheTwo() {
        app.open(MainActivity.Page.COMPARE);
        idle(20);
        press(KeyEvent.KEYCODE_BUTTON_A);
        assertEquals(Route.A, app.stage().route());
        press(KeyEvent.KEYCODE_BUTTON_R1);
        assertEquals(Route.C, app.stage().route());
        press(KeyEvent.KEYCODE_BUTTON_R1);
        assertEquals(Route.A, app.stage().route());
        press(KeyEvent.KEYCODE_BUTTON_B);
        assertEquals(MainActivity.Page.COMPARE, app.page());
    }

    @Test public void secondScreen() throws Exception {
        int id = ShadowDisplayManager.addDisplay("w620dp-h540dp-xhdpi");
        idle(20);
        app.open(MainActivity.Page.HOME);
        idle(20);
        picture("home_two_screens");
        TextView pick = find(app.getWindow().getDecorView(), "Bottom screen");
        assertNotNull("a Thor's two sizes are recognised", pick);
        pick.performClick();
        app.open(MainActivity.Page.STAGE);
        idle(20);
        assertTrue(app.onOtherScreen());
        assertTrue(app.stage().showing());
        picture("stage_remote_controls");
        app.open(MainActivity.Page.DETAILS); // also opens and closes a window on the other screen
        idle(20);
        app.open(MainActivity.Page.STAGE);
        idle(20);
        press(KeyEvent.KEYCODE_DPAD_RIGHT);
        assertEquals("input stays with the app", Route.B, app.stage().route());
        int stay = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE;
        assertEquals("a touch on the card leaves the buttons with the app", stay, app.remoteWindow().getWindow().getAttributes().flags & stay);
        app.onWindowFocusChanged(false);
        assertEquals("if they went there all the same, that window takes them", 0, app.remoteWindow().getWindow().getAttributes().flags & stay);
        assertTrue(app.remoteWindow().dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BUTTON_L1)));
        assertEquals(Route.A, app.stage().route());
        app.remoteWindow().dispatchKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BUTTON_B));
        idle(20);
        assertEquals("B works from there too", MainActivity.Page.CARD, app.page());
        app.refuse(id);
        app.open(MainActivity.Page.CARD);
        idle(20);
        picture("card_refused");
        assertNotNull(find(app.getWindow().getDecorView(), "Move the app to the bottom screen"));
        app.open(MainActivity.Page.STAGE);
        idle(20);
        ShadowDisplayManager.removeDisplay(id);
        idle(20);
        assertEquals("falls back when the screen goes away", MainActivity.Page.CARD, app.page());
    }

    @Test @Config(qualifiers = "w620dp-h540dp-land-xhdpi") public void smallScreen() throws Exception {
        picture("small_home");
        app.open(MainActivity.Page.CARD);
        idle(20);
        picture("small_card");
        press(KeyEvent.KEYCODE_BUTTON_A);
        assertEquals(MainActivity.Page.STAGE, app.page());
    }

    @Test @Config(qualifiers = "w800dp-h450dp-land-xhdpi") public void otherScreensAreNumbered() {
        ShadowDisplayManager.addDisplay("w620dp-h540dp-xhdpi");
        idle(20);
        app.open(MainActivity.Page.HOME);
        assertNotNull(find(app.getWindow().getDecorView(), "Screen 2"));
    }

    private static TextView find(View v, String prefix) {
        if (v instanceof TextView t && t.isClickable() && t.getText().toString().startsWith(prefix)) return t;
        if (v instanceof ViewGroup g)
            for (int i = 0; i < g.getChildCount(); i++) {
                TextView t = find(g.getChildAt(i), prefix);
                if (t != null) return t;
            }
        return null;
    }
}
