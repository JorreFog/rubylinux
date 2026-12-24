package io.github.rubylinux.hdrlab;

import io.github.rubylinux.hdrlab.Verdict.Outcome;

/** One screen's next step for streaming, from the low run. Every way through ends in something to do. */
final class Advice {
    /** What Advice needs to know; Results implements it. */
    interface Answers {
        Answer get(Question question, Route route);
        /** Why the path couldn't be shown, or null. */
        String failure(Route route);
        Verdict verdict(Route route);
    }

    static final String REPORTS = "Save this report, run HDR check on your computer, and share both reports.";
    static final String STOCK = "Use stock Moonlight at 1080p.";
    static final String PATCHED = "Try the patched Moonlight with Pre-rotated HDR turned on.";
    static final String ONLY_CHECK = " Only HDR check can tell HDR from a good conversion to SDR, so run it on both paths.";
    static final String RUN_CHECK = " Run HDR check to see which way the picture really went.";

    static final String ONLY_4K = "Only 4K video kept the highlights. Try stock Moonlight at 4K.";

    private Advice() {}

    static String of(Answers in) {
        // Neither Moonlight shows its picture along D, and 4K is a choice, so these don't decide.
        StringBuilder s = new StringBuilder(decide(in));
        if (in.verdict(Route.B).outcome == Outcome.WRONG) s.append(" Path B is decoded wrongly, so stay away from 4K.");
        if (in.verdict(Route.D).outcome == Outcome.WRONG) s.append(" Path D is decoded wrongly. Moonlight doesn't use it, but please mention it when you share the report.");
        return s.toString();
    }

    private static String decide(Answers in) {
        Verdict a = in.verdict(Route.A), b = in.verdict(Route.B), c = in.verdict(Route.C);
        if (a.outcome == Outcome.WRONG)
            return "Path A is decoded wrongly on this screen, so don't rely on either Moonlight for HDR yet. " + REPORTS;
        boolean aKept = a.outcome == Outcome.KEPT, cKept = c.outcome == Outcome.KEPT;
        boolean cTurned = in.get(Question.UPRIGHT, Route.C) == Answer.LESS;
        if (in.failure(Route.A) != null)
            return "Path A couldn't be shown, and both Moonlights need video like it. " + REPORTS;
        if (in.get(Question.UPRIGHT, Route.A) == Answer.LESS)
            return "Path A is turned or mirrored, which normal video never should be. " + REPORTS;

        String cBad = c.outcome == Outcome.WRONG ? "Path C is decoded wrongly" : cTurned ? "Path C is turned or mirrored"
                : in.failure(Route.C) != null ? "Path C couldn't be shown" : null;
        if (cBad != null) {
            if (aKept) return STOCK + " Path A kept the highlights. " + cBad + ", so leave the patched Moonlight alone." + fourK(b) + RUN_CHECK;
            if (a.outcome == Outcome.LOST && b.outcome == Outcome.KEPT) return ONLY_4K + " " + cBad + "." + RUN_CHECK;
            if (a.outcome == Outcome.LOST) return cBad + " and path A lost the highlights, so neither Moonlight will help yet. " + REPORTS;
            return finish(Route.A, in);
        }
        if (aKept && c.outcome == Outcome.LOST)
            return STOCK + " Path A kept the highlights and path C lost them." + fourK(b) + RUN_CHECK;
        if (aKept && cKept) {
            Answer better = in.get(Question.COMPARE, Route.C);
            if (better == null) return "Paths A and C both keep highlights. Next, open Compare paths and say whether C looks better than A." + ONLY_CHECK;
            if (better == Answer.MORE) return PATCHED + " Both paths keep highlights, and C looks better." + ONLY_CHECK;
            return STOCK + " Paths A and C both keep highlights, and C looks no better." + fourK(b) + ONLY_CHECK;
        }
        if (a.outcome == Outcome.LOST && cKept) {
            Answer better = in.get(Question.COMPARE, Route.C);
            if (better == null || better == Answer.MORE) return PATCHED + " Path C kept the highlights and path A lost them." + RUN_CHECK;
            return "Path C kept highlights that A lost, yet C didn't look better. Look at Compare paths again, and at the first two cards for A and C. If your answers stay the same: " + REPORTS;
        }
        if (a.outcome == Outcome.LOST && c.outcome == Outcome.LOST) {
            if (b.outcome == Outcome.KEPT) return ONLY_4K + RUN_CHECK;
            return "Paths A and C both lost the highlights, so neither Moonlight will help yet. Check that HDR isn't turned off in Android's settings. " + REPORTS;
        }
        return finish(a.outcome == Outcome.UNCLEAR ? Route.A : Route.C, in);
    }

    private static String fourK(Verdict b) { return b.outcome == Outcome.LOST ? " Stay at 1080p: 4K lost the highlights." : ""; }

    private static String finish(Route r, Answers in) {
        if (in.get(Question.STEPS, r) == null && in.failure(Route.E) != null)
            return "The SDR reference, path E, couldn't be shown, so there is nothing to compare with. " + REPORTS;
        for (Question q : new Question[] {Question.HIGHLIGHT, Question.LAYER, Question.STEPS, Question.TOP})
            if (in.get(q, r) == null)
                return "Next, in the low run, open \u201c" + q.card.title + "\u201d, look at path " + r + (q == Question.LAYER ? " with Y pressed" : q.needsReference ? " and the SDR reference, E," : "") + " and answer for it.";
        return "The answers for path " + r + " don't fit together. Look at the first two cards again in the low run. If they still don't: " + REPORTS;
    }
}
