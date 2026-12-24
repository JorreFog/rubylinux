package io.github.rubylinux.hdrlab;

import android.content.Context;
import android.content.res.AssetFileDescriptor;
import android.media.MediaCodec;
import android.media.MediaExtractor;
import android.media.MediaFormat;
import android.os.Handler;
import android.os.Looper;
import android.view.Surface;

/** Keeps one card on one surface, over one route, on its own thread, until stop(). */
class Player extends Thread {
    interface Listener {
        /** On the main thread. failed: nothing is on the surface. */
        void onNote(String note, boolean failed);
    }

    private static final long FRAME_MS = 33;
    static final long STOP_MS = 500;
    private final Context context;
    private final Surface surface;
    private final Card card;
    private final Route route;
    private final Listener listener;
    private final Handler main = new Handler(Looper.getMainLooper());
    private volatile boolean stopping;

    Player(Context context, Surface surface, Card card, Route route, Listener listener) {
        super("card-player");
        setDaemon(true);
        this.context = context;
        this.surface = surface;
        this.card = card;
        this.route = route;
        this.listener = listener;
    }

    /** Asks it to stop, without waiting. */
    void askToStop() {
        stopping = true;
        interrupt();
    }

    /**
     * Must be called before the surface goes away. Waits for the thread to let go of it, but not
     * for long: a hung decoder or graphics driver must not freeze the app.
     * Returns false if it is still running.
     */
    boolean finish() {
        askToStop();
        try {
            join(STOP_MS);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
        return !isAlive();
    }

    private void note(String text, boolean failed) {
        main.post(() -> { if (!stopping) listener.onNote(text, failed); });
    }

    @Override public void run() {
        try {
            if (route.isVideo()) playClip(); else drawPattern();
        } catch (InterruptedException e) {
            // stop() was called
        } catch (Exception | LinkageError e) {
            String why = e.getMessage() == null ? e.getClass().getSimpleName() : e.getMessage();
            if (!stopping) note("failed: " + why, true);
        }
    }

    private void drawPattern() throws InterruptedException {
        long r = HdrPresent.open(surface, route != Route.D, route == Route.E, card.maxCll, card.maxFall);
        if (r == 0) {
            note("failed: " + HdrPresent.lastError(), true);
            return;
        }
        try {
            // Redrawn like video, so the layer behaves as it would in a stream.
            for (int frame = 0; !stopping; frame++) {
                if (!HdrPresent.draw(r, card.pattern, card.param)) {
                    note("failed: " + HdrPresent.lastError(), true);
                    return;
                }
                if (frame == 10) note(HdrPresent.status(r), false);
                Thread.sleep(FRAME_MS);
            }
        } finally {
            HdrPresent.close(r);
        }
    }

    private void playClip() throws Exception {
        String file = card.id + (route == Route.B ? "_2160p.mp4" : "_1080p.mp4");
        MediaExtractor extractor = new MediaExtractor();
        MediaCodec codec = null;
        try (AssetFileDescriptor fd = context.getAssets().openFd(file)) {
            extractor.setDataSource(fd);
            extractor.selectTrack(0);
            MediaFormat format = extractor.getTrackFormat(0);
            codec = MediaCodec.createDecoderByType(format.getString(MediaFormat.KEY_MIME));
            codec.configure(format, surface, null, 0);
            codec.start();
            decode(extractor, codec);
        } finally {
            if (codec != null) codec.release();
            extractor.release();
        }
    }

    private void decode(MediaExtractor extractor, MediaCodec codec) throws InterruptedException {
        MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
        boolean inputDone = false;
        int frames = 0;
        long next = System.nanoTime();
        while (!stopping) {
            if (!inputDone) {
                int in = codec.dequeueInputBuffer(0);
                if (in >= 0) {
                    int size = extractor.readSampleData(codec.getInputBuffer(in), 0);
                    if (size < 0) {
                        codec.queueInputBuffer(in, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM);
                        inputDone = true;
                    } else {
                        codec.queueInputBuffer(in, 0, size, extractor.getSampleTime(), 0);
                        extractor.advance();
                    }
                }
            }
            int out = codec.dequeueOutputBuffer(info, 10_000);
            if (out >= 0) {
                boolean last = (info.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0;
                next = Math.max(next + FRAME_MS * 1_000_000, System.nanoTime());
                Thread.sleep(Math.max(0, (next - System.nanoTime()) / 1_000_000));
                codec.releaseOutputBuffer(out, info.size > 0);
                if (++frames == 10) note(describe(codec), false);
                if (last) { // start over; the last picture stays up meanwhile
                    codec.flush();
                    extractor.seekTo(0, MediaExtractor.SEEK_TO_PREVIOUS_SYNC);
                    inputDone = false;
                }
            }
        }
    }

    private static String describe(MediaCodec codec) {
        MediaFormat f = codec.getOutputFormat();
        int transfer = f.getInteger(MediaFormat.KEY_COLOR_TRANSFER, 0);
        return f.getInteger(MediaFormat.KEY_WIDTH, 0) + "x" + f.getInteger(MediaFormat.KEY_HEIGHT, 0) + " HEVC from " + codec.getName()
                + ", output marked " + (transfer == MediaFormat.COLOR_TRANSFER_ST2084 ? "PQ" : "transfer " + transfer)
                + ", HDR metadata " + (f.containsKey(MediaFormat.KEY_HDR_STATIC_INFO) ? "present" : "missing");
    }
}
