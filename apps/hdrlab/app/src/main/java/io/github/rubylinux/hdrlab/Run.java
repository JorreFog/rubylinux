package io.github.rubylinux.hdrlab;

/** Answers are kept apart by brightness slider level. The low run decides; the high run is for the report. */
enum Run {
    LOW("Low run", "slider about half"),
    HIGH("High run", "slider near the top");

    final String title, slider;

    Run(String title, String slider) {
        this.title = title;
        this.slider = slider;
    }
}
