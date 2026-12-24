package io.github.rubylinux.hdrlab;

import android.view.Surface;

/** Bridge to native/hdrpresent. One renderer belongs to one thread. */
final class HdrPresent {
    static { System.loadLibrary("hdrlab"); }
    private HdrPresent() {}

    /** Returns 0 on failure; lastError() on the same thread says why. */
    static native long open(Surface surface, boolean prerotate, boolean sdr, float maxCll, float maxFall);
    static native boolean draw(long renderer, int pattern, float param);
    static native String status(long renderer);
    static native void close(long renderer);
    static native String lastError();
    static native String surfaceFormats(Surface surface);
}
