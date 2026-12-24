package io.github.rubylinux.hdrlab;

/** The ways a picture can reach the screen. */
enum Route {
    A("1080p video", "Normal landscape video, as most apps play it",
            "HDR Lab, ordinary landscape at 1080p"),
    B("4K video", "The same at 3840 x 2160, probably too big for the screen's own rotator",
            "HDR Lab, ordinary landscape at 4K"),
    C("Pre-rotated HDR10", "Drawn already turned to match the panel",
            "HDR Lab, pre-rotated"),
    D("HDR10 turned by Android", "Drawn in landscape, so Android has to turn it",
            "HDR Lab, HDR10 turned by Android"),
    E("SDR reference", "Plain 8-bit SDR, to compare against", null);

    /** The paths being tested. */
    static final Route[] HDR = {A, B, C, D};
    final String title, detail;
    final String checkLabel; // what tools/hdrcheck calls it, numbered in this order

    Route(String title, String detail, String checkLabel) {
        this.title = title;
        this.detail = detail;
        this.checkLabel = checkLabel;
    }

    boolean isVideo() { return this == A || this == B; }

    /** The next of these in either direction, going round. */
    Route step(int by, Route... among) {
        int at = java.util.Arrays.asList(among).indexOf(this);
        return among[Math.floorMod(at + by, among.length)];
    }
}
