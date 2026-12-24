package io.github.rubylinux.hdrlab;

import java.util.function.Function;

/**
 * What the answers for one path add up to. Eyes can see that highlights were clipped or that the
 * signal was decoded wrongly. They can't tell HDR from a good conversion to SDR, so nothing here
 * claims HDR.
 */
final class Verdict {
    enum Outcome {
        KEPT("Highlights kept"),
        LOST("Highlights lost"),
        WRONG("Decoded wrongly"),
        UNCLEAR("Unclear");

        final String label;

        Outcome(String label) { this.label = label; }
    }

    final Outcome outcome;
    final String reason; // why it is unclear, or a note, or null

    static final String TOP_NOTE = "but the last two steps differ. That can be fine. Look once more at whether the SDR square is much brighter";

    private Verdict(Outcome outcome, String reason) {
        this.outcome = outcome;
        this.reason = reason;
    }

    String text() { return reason == null ? outcome.label : outcome.label + (outcome == Outcome.KEPT ? ", " : ": ") + reason; }

    static Verdict unclear(String reason) { return new Verdict(Outcome.UNCLEAR, reason); }

    /** @param answer the answer to a question about this path, or null */
    static Verdict of(Function<Question, Answer> answer) {
        Answer highlight = answer.apply(Question.HIGHLIGHT), layer = answer.apply(Question.LAYER);
        Answer steps = answer.apply(Question.STEPS), top = answer.apply(Question.TOP);
        if (layer == Answer.LESS) return new Verdict(Outcome.WRONG, null);
        if (answer.apply(Question.UPRIGHT) == Answer.LESS) return unclear("the picture is turned or mirrored");
        if (highlight != null && highlight != Answer.MORE && steps != null && steps != Answer.MORE && top != Answer.LESS)
            return new Verdict(Outcome.LOST, null);
        for (Question q : new Question[] {Question.HIGHLIGHT, Question.LAYER, Question.STEPS, Question.TOP})
            if (answer.apply(q) == null) return unclear("not all answered yet");
        if (highlight == Answer.MORE && steps == Answer.MORE) return new Verdict(Outcome.KEPT, top == Answer.MORE ? null : TOP_NOTE);
        return unclear("the answers don't fit together");
    }
}
