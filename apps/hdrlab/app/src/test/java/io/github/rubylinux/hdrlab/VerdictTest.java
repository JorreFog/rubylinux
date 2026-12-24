package io.github.rubylinux.hdrlab;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;

import io.github.rubylinux.hdrlab.Verdict.Outcome;
import java.util.EnumMap;
import java.util.Map;
import java.util.function.DoubleUnaryOperator;
import org.junit.Test;

/** Simulates what each kind of screen path does to the cards, answers as an attentive person would, and checks the advice. */
public class VerdictTest {
    // ---- light coming out, 1 = as bright as an SDR layer's white, for a PQ signal in nits ----

    static double pq(double nits) {
        double y = Math.pow(nits / 1e4, 2610 / 16384.0);
        return Math.pow((3424 / 4096.0 + 2413 / 128.0 * y) / (1 + 2392 / 128.0 * y), 2523 / 32.0);
    }

    static DoubleUnaryOperator hardware(double peak) { // straight up to half the peak, then rolled off
        double k = peak / 2;
        return n -> (n < k ? n : k + k * (1 - Math.exp(-(n - k) / k))) / peak;
    }

    static double hlg(double nits) {
        double e = pq(nits);
        return Math.pow(e <= .5 ? e * e / 3 : (Math.exp((e - .55991073) / .17883277) + .28466892) / 12, 1.2);
    }

    /** Android 13's own tone mapping onto a 500-nit screen. */
    static double toneMapped(double nits) {
        double[] in = {1e-3, 10, 100, 203, 325, 500, 1000, 4000, 10000}, out = {2e-6, .02, .2, .406, .65, .732, .866, 1, 1};
        for (int i = 1; i < in.length; i++)
            if (nits <= in[i]) return out[i - 1] + (out[i] - out[i - 1]) * Math.log(Math.max(nits, 1e-3) / in[i - 1]) / Math.log(in[i] / in[i - 1]);
        return 1;
    }

    enum Kind {
        HW420(hardware(420), Outcome.KEPT),
        HW918(hardware(918), Outcome.KEPT),
        TONE_MAPPED(VerdictTest::toneMapped, Outcome.KEPT),
        RAW_PQ(n -> Math.pow(pq(n), 2.2), Outcome.WRONG),
        AS_HLG(VerdictTest::hlg, Outcome.WRONG),
        CLIPPED(n -> Math.min(n / 203, 1), Outcome.LOST);

        final DoubleUnaryOperator light;
        final Outcome expected;

        Kind(DoubleUnaryOperator light, Outcome expected) {
            this.light = light;
            this.expected = expected;
        }

        double ratio(double a, double b) { return light.applyAsDouble(a) / light.applyAsDouble(b); }

        int levels() {
            double[] n = {100, 203, 400, 600, 800, 1000, 2000, 4000, 10000};
            int out = 1;
            for (int i = 1; i < n.length; i++) if (ratio(n[i], n[i - 1]) > 1.03) out++;
            return out;
        }

        Answer answer(Question q) {
            double white = light.applyAsDouble(1000); // the SDR layer is 1
            return switch (q) {
                case HIGHLIGHT -> ratio(1000, 203) > 1.1 ? Answer.MORE : Answer.SAME;
                case LAYER -> white > .95 ? Answer.MORE : white > .7 ? Answer.SAME : Answer.LESS;
                case STEPS -> levels() > CLIPPED.levels() ? Answer.MORE : Answer.SAME;
                case TOP -> ratio(10000, 4000) > 1.03 ? Answer.LESS : Answer.MORE;
                default -> null;
            };
        }

        /** Does the left square stand out more here than there? */
        Answer against(Kind other) {
            double r = ratio(1000, 203) / other.ratio(1000, 203);
            return r > 1.15 ? Answer.MORE : r < 1 / 1.15 ? Answer.LESS : Answer.SAME;
        }
    }

    // ---- one screen's answers ----

    private static final class Sheet implements Advice.Answers {
        final Map<Route, Map<Question, Answer>> answers = new EnumMap<>(Route.class);
        final Map<Route, String> failures = new EnumMap<>(Route.class);

        Sheet put(Route r, Question q, Answer a) {
            answers.computeIfAbsent(r, x -> new EnumMap<>(Question.class)).put(q, a);
            return this;
        }
        Sheet put(Route r, Kind k) {
            for (Question q : new Question[] {Question.HIGHLIGHT, Question.LAYER, Question.STEPS, Question.TOP}) put(r, q, k.answer(q));
            return this;
        }
        Sheet compare(Answer a) { return put(Route.C, Question.COMPARE, a); }
        Sheet fail(Route r) { failures.put(r, "no"); return this; }

        @Override public Answer get(Question q, Route r) { return answers.getOrDefault(r, Map.of()).get(q); }
        @Override public String failure(Route r) { return failures.get(r); }
        @Override public Verdict verdict(Route r) { return failure(r) != null ? Verdict.unclear("it couldn't be shown") : Verdict.of(q -> get(q, r)); }
    }

    private static Sheet sheet(Kind a, Kind c) { return new Sheet().put(Route.A, a).put(Route.C, c).compare(c.against(a)); }

    private static void starts(String with, Sheet s) {
        String advice = Advice.of(s);
        assertTrue(advice, advice.startsWith(with));
    }

    // ---- tests ----

    @Test public void everyKindOfPathGetsTheRightName() {
        for (Kind k : Kind.values()) assertEquals(k.name(), k.expected, new Sheet().put(Route.A, k).verdict(Route.A).outcome);
    }

    @Test public void adviceForEveryPairOfPaths() {
        for (Kind a : Kind.values())
            for (Kind c : Kind.values()) {
                Sheet s = sheet(a, c);
                String advice = Advice.of(s), name = "A " + a + ", C " + c + ": " + advice;
                boolean wrong = a.expected == Outcome.WRONG;
                boolean better = c.expected == Outcome.KEPT && (a.expected == Outcome.LOST || c.against(a) == Answer.MORE);
                if (wrong) {
                    assertTrue(name, advice.startsWith("Path A is decoded wrongly") && advice.contains("either Moonlight") && advice.contains("both reports"));
                } else if (better) {
                    assertTrue(name, advice.startsWith(Advice.PATCHED));
                } else if (a.expected == Outcome.KEPT) {
                    assertTrue(name, advice.startsWith(Advice.STOCK));
                    assertEquals(name, c.expected == Outcome.WRONG, advice.contains("leave the patched Moonlight alone"));
                } else {
                    assertTrue(name, advice.contains("neither Moonlight will help") && advice.contains("both reports"));
                }
                if (!wrong && a.expected == Outcome.KEPT && c.expected == Outcome.KEPT)
                    assertTrue(name, advice.contains("Only HDR check can tell HDR from a good conversion"));
                assertTrue(name, advice.contains("HDR check"));
            }
    }

    @Test public void theCasesThatMatterMost() {
        starts(Advice.STOCK, sheet(Kind.HW420, Kind.HW420));
        starts(Advice.STOCK, sheet(Kind.HW918, Kind.HW918));
        starts(Advice.STOCK, sheet(Kind.TONE_MAPPED, Kind.HW420));   // eyes can't tell these apart
        starts(Advice.PATCHED, sheet(Kind.TONE_MAPPED, Kind.HW918));
        starts(Advice.PATCHED, sheet(Kind.CLIPPED, Kind.HW420));
        starts("Path C is decoded wrongly", sheet(Kind.CLIPPED, Kind.RAW_PQ));
        starts(Advice.STOCK, sheet(Kind.TONE_MAPPED, Kind.RAW_PQ));
        starts("Path A is decoded wrongly", sheet(Kind.AS_HLG, Kind.HW918));
    }

    /** A screen that follows the card's 10000-nit metadata may keep 4000 and 10000 nits apart. */
    @Test public void differentLastStepsAreOnlyANote() {
        Sheet s = sheet(Kind.HW420, Kind.HW420).put(Route.A, Question.TOP, Answer.LESS);
        for (Answer layer : new Answer[] {Answer.MORE, Answer.SAME}) {
            Verdict v = s.put(Route.A, Question.LAYER, layer).verdict(Route.A);
            assertEquals(Outcome.KEPT, v.outcome);
            assertTrue(v.text(), v.text().contains("last two steps differ"));
        }
        starts(Advice.STOCK, s);
        assertEquals(Outcome.WRONG, s.put(Route.A, Question.LAYER, Answer.LESS).verdict(Route.A).outcome);
        assertEquals("before Y was tried", Outcome.UNCLEAR, s.put(Route.A, Question.LAYER, null).verdict(Route.A).outcome);
    }

    @Test public void highlightsAreNotCalledKeptBeforeWrongDecodingIsRuledOut() {
        for (Question q : new Question[] {Question.HIGHLIGHT, Question.LAYER, Question.STEPS, Question.TOP})
            assertEquals(q.name(), Outcome.UNCLEAR, new Sheet().put(Route.A, Kind.HW420).put(Route.A, q, null).verdict(Route.A).outcome);
    }

    @Test public void informationalCardsNeverDecide() {
        for (Question q : new Question[] {Question.RAMP, Question.COLOURS, Question.BLACK})
            for (Answer a : Answer.values()) assertEquals(Outcome.KEPT, new Sheet().put(Route.A, Kind.HW420).put(Route.A, q, a).verdict(Route.A).outcome);
    }

    @Test public void turnedOrFailedPathsAreNeverRecommended() {
        Sheet turnedC = sheet(Kind.CLIPPED, Kind.HW918).put(Route.C, Question.UPRIGHT, Answer.LESS);
        assertEquals("Unclear: the picture is turned or mirrored", turnedC.verdict(Route.C).text());
        assertFalse(Advice.of(turnedC).contains(Advice.PATCHED));
        starts(Advice.STOCK, sheet(Kind.HW420, Kind.HW918).put(Route.C, Question.UPRIGHT, Answer.LESS));
        starts("Path A is turned", sheet(Kind.HW420, Kind.HW918).put(Route.A, Question.UPRIGHT, Answer.LESS));
        starts(Advice.STOCK, sheet(Kind.HW420, Kind.HW918).fail(Route.C));
        starts("Path C couldn't be shown", sheet(Kind.CLIPPED, Kind.HW918).fail(Route.C));
        starts("Path A couldn't be shown", sheet(Kind.HW420, Kind.HW918).fail(Route.A));
    }

    @Test public void fourK() {
        assertTrue(Advice.of(sheet(Kind.HW420, Kind.HW420).put(Route.B, Kind.CLIPPED)).contains("Stay at 1080p"));
        starts("Only 4K", sheet(Kind.CLIPPED, Kind.CLIPPED).put(Route.B, Kind.HW420));
        starts("Only 4K", sheet(Kind.CLIPPED, Kind.RAW_PQ).put(Route.B, Kind.HW420));
    }

    @Test public void wrongDecodingOnBOrDIsASideNote() {
        for (Kind c : new Kind[] {Kind.HW420, Kind.RAW_PQ, Kind.CLIPPED}) {
            String b = Advice.of(sheet(Kind.HW420, c).put(Route.B, Kind.RAW_PQ)), d = Advice.of(sheet(Kind.HW420, c).put(Route.D, Kind.AS_HLG));
            assertTrue(b, b.startsWith(Advice.STOCK) && b.contains("stay away from 4K"));
            assertTrue(d, d.startsWith(Advice.STOCK) && d.contains("Path D is decoded wrongly"));
        }
        assertTrue(Advice.of(sheet(Kind.CLIPPED, Kind.HW420).put(Route.D, Kind.RAW_PQ)).startsWith(Advice.PATCHED));
    }

    /** Every possible set of answers for A and C leads to something to do, and nothing overclaims. */
    @Test public void noDeadEnds() {
        Answer[] any = {null, Answer.MORE, Answer.SAME, Answer.LESS};
        Question[] asked = {Question.HIGHLIGHT, Question.LAYER, Question.STEPS, Question.TOP};
        int n = 0;
        for (int i = 0; i < 1 << 18; i++) {
            Sheet s = new Sheet();
            for (int q = 0; q < 4; q++) {
                s.put(Route.A, asked[q], any[i >> 2 * q & 3]);
                s.put(Route.C, asked[q], any[i >> 8 + 2 * q & 3]);
            }
            s.compare(any[i >> 16 & 3]);
            String advice = Advice.of(s);
            assertTrue(advice, advice.contains("Moonlight ") || advice.contains("open ") || advice.contains("HDR check") || advice.contains("Look at"));
            String low = advice.toLowerCase();
            assertFalse(advice, low.contains("confirm") || low.contains("consistent with") || low.contains("real hdr"));
            if (advice.startsWith(Advice.PATCHED)) assertEquals(Outcome.KEPT, s.verdict(Route.C).outcome);
            if (advice.startsWith(Advice.STOCK)) assertEquals(Outcome.KEPT, s.verdict(Route.A).outcome);
            if (s.verdict(Route.A).outcome == Outcome.WRONG) assertTrue(advice, advice.startsWith("Path A is decoded wrongly"));
            if (s.verdict(Route.C).outcome == Outcome.WRONG) assertFalse(advice, advice.contains(Advice.PATCHED));
            n++;
        }
        assertEquals(262144, n);
    }

    @Test public void keptButNotBetterEndsInReports() {
        for (Answer a : new Answer[] {Answer.SAME, Answer.LESS}) {
            String advice = Advice.of(sheet(Kind.CLIPPED, Kind.HW420).compare(a));
            assertTrue(advice, advice.contains("Compare paths again") && advice.endsWith("If your answers stay the same: " + Advice.REPORTS));
        }
    }

    @Test public void nextStepIsNamed() {
        starts("Next, in the low run, open \u201cHighlight beside white\u201d, look at path A and", new Sheet());
        starts("Next, in the low run, open \u201cHighlight beside white\u201d, look at path C with Y", sheet(Kind.HW420, Kind.HW420).put(Route.C, Question.LAYER, null));
        starts("Next, in the low run, open \u201cHighlight steps\u201d, look at path A and the SDR reference", new Sheet().put(Route.A, Kind.HW420).put(Route.A, Question.STEPS, null));
        starts("The SDR reference, path E, couldn't", new Sheet().put(Route.A, Kind.HW420).put(Route.A, Question.STEPS, null).fail(Route.E));
        assertTrue(Advice.of(sheet(Kind.HW420, Kind.HW420).compare(null)).contains("Compare paths"));
        for (Question q : Question.values()) {
            assertNotNull(q.label(Answer.MORE));
            assertNotNull(q.label(Answer.LESS));
        }
        assertNull(Question.TOP.label(Answer.SAME));
    }

    // ---- small parts ----

    @Test public void routesGoRound() {
        assertEquals(Route.E, Route.A.step(-1, Route.values()));
        assertEquals(Route.A, Route.E.step(1, Route.values()));
        assertEquals(Route.C, Route.A.step(1, Route.A, Route.C));
        assertEquals(Route.A, Route.C.step(1, Route.A, Route.C));
    }

    private static Budget budget(int boot, String[] store) {
        return new Budget(8000, 5000, 500, boot, new Budget.Store() {
            @Override public String load() { return store[0]; }
            @Override public void save(String state) { store[0] = state; }
        });
    }

    @Test public void budgetOnlyFillsUpAfterUnbrokenBlack() {
        Budget b = budget(1, new String[1]);
        b.start(0);
        b.stop(3000);
        b.start(7900); // 4.9 s of black isn't enough
        assertEquals(5000, b.left(7900));
        b.stop(12900);
        assertEquals(0, b.left(12900));
        assertEquals(5000, b.restNeeded(12900));
        assertEquals(0, b.restNeeded(17900));
        assertEquals(8000, b.left(17900));
    }

    @Test public void budgetOutlivesTheApp() {
        String[] store = {null};
        budget(1, store).start(100_000); // and the app is killed while lit
        Budget next = budget(1, store);
        assertEquals("6 s later", 2000, next.left(106_000));
        assertEquals("the rest starts when it is found out", 2000, next.left(110_900));
        assertEquals(8000, next.left(111_000));
        next.start(111_000);
        next.stop(119_000);
        assertEquals(5000, budget(1, store).restNeeded(119_000));
        assertEquals("restarted, clock counts from 0", 0, budget(2, store).restNeeded(20_000));
        assertEquals("restarted, clock already past the old time", 0, budget(2, store).restNeeded(119_500));
        assertEquals("restart not counted by the system", 0, budget(1, store).restNeeded(20_000));
        store[0] = "nonsense";
        assertEquals(5000, budget(1, store).restNeeded(119_000));
    }
}
