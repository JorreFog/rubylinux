package io.github.rubylinux.hdrlab;

import java.util.ArrayList;
import java.util.List;

/** What the app asks about a card, once per path and run. */
enum Question {
    HIGHLIGHT(Card.HIGHLIGHT, "Next to the white square, the left square is\u2026", "Brighter", "The same", "Dimmer"),
    // Real HDR and tone mapping reach 85 to 100% of the SDR layer here, PQ shown as plain gamma about half, PQ read as HLG a fifth.
    LAYER(Card.HIGHLIGHT, "With the SDR square added (press Y), the left square is\u2026", "As bright, or brighter", "A little dimmer", "Much dimmer"),
    STEPS(Card.STEPS, "Compared with the SDR reference (E), you can tell apart\u2026", "More squares", "As many", "Fewer"),
    // 4000 and 10000 nits. Most screens have levelled off by then and undecoded PQ hasn't, but the card declares
    // 10000 nits, so a screen that follows the metadata may tell them apart too. Only worth a note.
    TOP(Card.STEPS, "The last two squares look\u2026", "The same", null, "Different"),
    RAMP(Card.RAMP, "The band has\u2026", "No stripes", "Faint stripes", "Clear stripes"),
    COLOURS(Card.COLOURS, "Compared with the SDR reference (E), the right-hand squares are\u2026", "More vivid", "The same", "Duller"),
    BLACK(Card.BLACK, "In a dark room, the squares are\u2026", "Barely visible", "Faint", "Easy to see"),
    UPRIGHT(Card.UPRIGHT, "The picture is\u2026", "Upright", null, "Turned or mirrored"),
    /** Stored under the first path: C against A, D against C. */
    COMPARE(Card.HIGHLIGHT, "", "Better", "The same", "Worse");

    final Card card;
    final String text;
    final boolean needsReference; // compares with path E
    private final String more, same, less;

    Question(Card card, String text, String more, String same, String less) {
        this.card = card;
        this.text = text;
        this.needsReference = text.contains("SDR reference (E)");
        this.more = more;
        this.same = same;
        this.less = less;
    }

    /** What an answer is called, or null if the question doesn't offer it. */
    String label(Answer a) { return a == Answer.MORE ? more : a == Answer.SAME ? same : less; }

    /** The questions on a card's own page. */
    static List<Question> on(Card card) {
        List<Question> out = new ArrayList<>();
        for (Question q : values()) if (q.card == card && q != COMPARE) out.add(q);
        return out;
    }
}
