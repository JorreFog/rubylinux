package io.github.rubylinux.hdrlab;

/** A test card. Pattern numbers match hp_pattern in hdrpresent.h; the clips show the same pictures. */
enum Card {
    HIGHLIGHT("highlight", 0, 1000, 1000, 100, R.drawable.card_highlight, "Highlight beside white",
            "Highlights kept: the left square shines clearly brighter than the white square beside it.",
            "On the SDR reference both squares are the same white."),
    STEPS("steps", 1, 0, 10000, 210, R.drawable.card_steps, "Highlight steps",
            "Highlights kept: the squares keep getting brighter well past the second one, then level off. The last two look the same.",
            "On the SDR reference everything from the second square on is one flat white."),
    RAMP("ramp", 2, 0, 1000, 100, R.drawable.card_ramp, "Smooth ramp",
            "What to expect: the grey band brightens evenly, or with faint stripes.",
            "For information only: it goes no brighter than SDR white, and an 8-bit link to the panel can add stripes to HDR too."),
    COLOURS("colours", 3, 0, 1000, 100, R.drawable.card_colours, "Vivid colours",
            "What to expect: in each group of three, the right-hand square has the purest colour.",
            "On the SDR reference the three squares differ in brightness, but barely in colour. For information only: a good SDR conversion can keep some of it."),
    BLACK("black", 4, 0, 1000, 100, R.drawable.card_black, "Near black",
            "What to expect: in a dark room only the last square or two can just be seen.",
            "For information only: the background is black on every path. Squares that stand out clearly mean the shadows were lifted."),
    UPRIGHT("upright", 5, 0, 1000, 100, R.drawable.card_upright, "Right way up",
            "TL is at the top left, BR at the bottom right, and the arrow points up.",
            "Not about HDR: it shows that no path turns or mirrors the picture.");

    final String id;
    final int pattern;
    final float param;
    final float maxCll, maxFall; // HDR metadata in nits; tools/make_clips.py puts the same in the clips
    final int thumbnail;
    final String title, look, reference;

    Card(String id, int pattern, float param, float maxCll, float maxFall, int thumbnail, String title, String look, String reference) {
        this.id = id;
        this.pattern = pattern;
        this.param = param;
        this.maxCll = maxCll;
        this.maxFall = maxFall;
        this.thumbnail = thumbnail;
        this.title = title;
        this.look = look;
        this.reference = reference;
    }

    /** The first two decide the result. */
    boolean decides() { return this == HIGHLIGHT || this == STEPS; }
}
