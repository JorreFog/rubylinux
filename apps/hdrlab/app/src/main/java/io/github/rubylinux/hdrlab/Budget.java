package io.github.rubylinux.hdrlab;

/**
 * Limits how long a card may be lit, however often it is restarted or switched. Only a stretch
 * of unbroken black fills it up again. The state is stored outside, so closing or killing the app
 * doesn't help either. Times are in milliseconds since boot.
 */
final class Budget {
    interface Store {
        String load(); // null if there is nothing yet
        void save(String state);
    }

    final long limit;
    private final long rest, least;
    private final int boot;
    private final Store store;
    private boolean mine; // this object lit the card
    // As last loaded.
    private long spent, since; // since: when it was lit, or went dark
    private boolean lit;

    /**
     * @param least how much must be left for a card to start at all
     * @param boot changes with every restart of the device, which also restarts the clock
     */
    Budget(long limit, long rest, long least, int boot, Store store) {
        this.limit = limit;
        this.rest = rest;
        this.least = least;
        this.boot = boot;
        this.store = store;
    }

    void start(long now) {
        load(now);
        if (lit) return;
        mine = true;
        save(spent, true, now);
    }

    void stop(long now) {
        load(now);
        if (lit) save(spent + now - since, false, now);
        mine = false;
    }

    long left(long now) {
        load(now);
        return Math.max(0, limit - spent - (lit ? now - since : 0));
    }

    /** How long it has to stay black before a card may start. */
    long restNeeded(long now) { return left(now) >= least ? 0 : since + rest - now; }

    private void save(long spent, boolean lit, long since) {
        this.spent = spent;
        this.lit = lit;
        this.since = since;
        store.save(boot + " " + spent + " " + lit + " " + since);
    }

    private void load(long now) {
        spent = 0;
        lit = false;
        since = now - rest;
        String state = store.load();
        if (state != null) {
            try {
                String[] s = state.split(" ");
                long then = Long.parseLong(s[3]);
                if (Integer.parseInt(s[0]) == boot && then <= now) { // else the device restarted, which takes longer than any rest
                    spent = Long.parseLong(s[1]);
                    lit = Boolean.parseBoolean(s[2]);
                    since = then;
                }
            } catch (RuntimeException e) {
                save(limit, false, now); // damaged: rest first
            }
        }
        // Lit by an app that was killed: nobody knows for how long, so count all of it and rest from now.
        if (lit && !mine) save(Math.min(limit, spent + now - since), false, now);
        if (!lit && now - since >= rest) spent = 0;
    }
}
