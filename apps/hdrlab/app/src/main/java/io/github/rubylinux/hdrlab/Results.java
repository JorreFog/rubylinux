package io.github.rubylinux.hdrlab;

import android.content.SharedPreferences;

/** What was shown and answered, kept per screen on this device only. */
final class Results {
    private final SharedPreferences store;

    Results(SharedPreferences store) { this.store = store; }

    /** Which way up a picture is doesn't depend on the slider, so that is asked once. */
    private static Run run(Run run, Card card) { return card == Card.UPRIGHT ? Run.LOW : run; }

    private static String key(String kind, int display, Object... parts) {
        StringBuilder s = new StringBuilder(kind).append('.').append(display);
        for (Object p : parts) s.append('.').append(p);
        return s.toString();
    }

    private String text(String key) { return store.getString(key, null); }
    private void put(String key, String value) { store.edit().putString(key, value).apply(); }

    // ---- what reached the screen ----

    /** The card was really on the screen. withSdr: with the ordinary SDR square beside it. */
    void shown(int display, Run run, Card card, Route route, boolean withSdr, String slider) {
        run = run(run, card);
        store.edit().remove(key("failed", display, card, route)).putString(key("shown", display, run, card, route, withSdr), slider)
                .putString(key("slider", display, run), slider).apply();
    }

    void failed(int display, Card card, Route route, String why) { put(key("failed", display, card, route), why); }

    String failure(int display, Card card, Route route) { return text(key("failed", display, card, route)); }

    /** Slider level the last time any card was shown in this run, or null. */
    String slider(int display, Run run) { return text(key("slider", display, run)); }

    private String shownAt(int display, Run run, Question q, Route route) {
        if (failure(display, q.card, route) != null) return null;
        run = run(run, q.card);
        String plain = text(key("shown", display, run, q.card, route, false)), added = text(key("shown", display, run, q.card, route, true));
        return q == Question.LAYER || plain == null ? added : plain;
    }

    boolean referenceShown(int display, Run run, Question q) { return shownAt(display, run, q, Route.E) != null; }

    /** Paths that failed, or weren't shown in this run, can't be answered. */
    boolean canAnswer(int display, Run run, Question q, Route route) {
        return shownAt(display, run, q, route) != null
                && (!q.needsReference || referenceShown(display, run, q))
                && (q != Question.COMPARE || shownAt(display, run, q, route == Route.C ? Route.A : Route.C) != null);
    }

    // ---- answers ----

    /** False, and nothing stored, if the path can't be answered. */
    boolean set(int display, Run run, Question q, Route route, Answer answer) {
        if (!canAnswer(display, run, q, route)) return false;
        put(key("answer", display, run(run, q.card), q, route), answer + "@" + shownAt(display, run, q, route));
        return true;
    }

    private String[] stored(int display, Run run, Question q, Route route) {
        String v = failure(display, q.card, route) != null ? null : text(key("answer", display, run(run, q.card), q, route));
        return v == null ? null : v.split("@", 2);
    }

    Answer get(int display, Run run, Question q, Route route) {
        String[] v = stored(display, run, q, route);
        return v == null ? null : Answer.valueOf(v[0]);
    }

    /** Slider level when the path was last shown before this answer. */
    String answeredAt(int display, Run run, Question q, Route route) {
        String[] v = stored(display, run, q, route);
        return v == null ? null : v[1];
    }

    /** Paths with every question on the card answered in this run. */
    int count(int display, Run run, Card card) {
        int n = 0;
        for (Route r : Route.HDR) {
            boolean all = true;
            for (Question q : Question.on(card)) all &= get(display, run, q, r) != null;
            if (all) n++;
        }
        return n;
    }

    // ---- notes ----

    /** What the renderer or decoder said the last time this route was used. */
    void setNote(int display, Route route, String note) { put(key("note", display, route), note); }
    String note(int display, Route route) { return text(key("note", display, route)); }

    void clear() { store.edit().clear().apply(); }

    // ---- conclusions ----

    Verdict verdict(int display, Run run, Route route) {
        for (Card c : new Card[] {Card.HIGHLIGHT, Card.STEPS}) if (failure(display, c, route) != null) return Verdict.unclear("it couldn't be shown");
        return Verdict.of(q -> get(display, run, q, route));
    }

    /** From the low run only. */
    String advice(int display) {
        return Advice.of(new Advice.Answers() {
            @Override public Answer get(Question q, Route r) { return Results.this.get(display, Run.LOW, q, r); }
            @Override public String failure(Route r) {
                String first = Results.this.failure(display, Card.HIGHLIGHT, r);
                return first != null ? first : Results.this.failure(display, Card.STEPS, r);
            }
            @Override public Verdict verdict(Route r) { return Results.this.verdict(display, Run.LOW, r); }
        });
    }
}
