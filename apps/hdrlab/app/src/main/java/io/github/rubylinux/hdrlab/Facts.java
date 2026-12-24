package io.github.rubylinux.hdrlab;

import android.content.Context;
import android.media.MediaCodecInfo;
import android.media.MediaCodecInfo.CodecProfileLevel;
import android.media.MediaCodecList;
import android.os.Build;
import android.provider.Settings;
import android.view.Display;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/** What Android says about the device and its screens. Nothing here identifies a person or a unit. */
final class Facts {
    private Facts() {}

    static String device() { return Build.MANUFACTURER + " " + Build.MODEL; }
    static String system() { return "Android " + Build.VERSION.RELEASE + ", build " + Build.DISPLAY; }

    /**
     * On a Thor "Top screen" and "Bottom screen", known by their two sizes together. Otherwise a
     * number: the display's own name can contain a person's name (a TV, say).
     */
    static String screenName(List<Display> all, int index) {
        String size = panel(all.get(index));
        int same = 0;
        boolean top = false, bottom = false;
        for (Display d : all) {
            String s = panel(d);
            if (s.equals(size)) same++;
            top |= s.equals(THOR_TOP);
            bottom |= s.equals(THOR_BOTTOM);
        }
        if (top && bottom && same == 1 && size.equals(THOR_TOP)) return "Top screen";
        if (top && bottom && same == 1 && size.equals(THOR_BOTTOM)) return "Bottom screen";
        return "Screen " + (index + 1);
    }

    private static final String THOR_TOP = "1080 x 1920", THOR_BOTTOM = "1080 x 1240";

    /** Short side first, however the panel is mounted. */
    private static String panel(Display d) {
        int w = d.getMode().getPhysicalWidth(), h = d.getMode().getPhysicalHeight();
        return Math.min(w, h) + " x " + Math.max(w, h);
    }

    static String size(Display d) { return d.getMode().getPhysicalWidth() + " x " + d.getMode().getPhysicalHeight(); }

    /** Label and value pairs. */
    static List<String[]> screen(Display d) {
        List<String[]> out = new ArrayList<>();
        out.add(new String[] {"Panel", size(d) + ", " + Math.round(d.getMode().getRefreshRate()) + " Hz"});
        out.add(new String[] {"Turned", d.getRotation() * 90 + " degrees from the panel's own direction"});
        Display.HdrCapabilities hdr = d.getHdrCapabilities();
        out.add(new String[] {"HDR types", hdr == null ? "none" : hdrTypes(hdr.getSupportedHdrTypes())});
        if (hdr != null && hdr.getSupportedHdrTypes().length > 0)
            out.add(new String[] {"Claims", String.format(Locale.ROOT, "%.0f nits peak, %.0f average, %.4f black",
                    hdr.getDesiredMaxLuminance(), hdr.getDesiredMaxAverageLuminance(), hdr.getDesiredMinLuminance())});
        out.add(new String[] {"Wide colour", d.isWideColorGamut() ? "yes" : "no"});
        return out;
    }

    static String hdrTypes(int[] types) {
        if (types == null || types.length == 0) return "none";
        StringBuilder s = new StringBuilder();
        for (int t : types) {
            if (s.length() > 0) s.append(", ");
            s.append(t == Display.HdrCapabilities.HDR_TYPE_DOLBY_VISION ? "Dolby Vision" : t == Display.HdrCapabilities.HDR_TYPE_HDR10 ? "HDR10"
                    : t == Display.HdrCapabilities.HDR_TYPE_HLG ? "HLG" : t == Display.HdrCapabilities.HDR_TYPE_HDR10_PLUS ? "HDR10+" : "type " + t);
        }
        return s.toString();
    }

    /** One line per video decoder with an HDR10 profile. */
    static List<String> hdrDecoders() {
        List<String> out = new ArrayList<>();
        for (MediaCodecInfo codec : new MediaCodecList(MediaCodecList.REGULAR_CODECS).getCodecInfos()) {
            if (codec.isEncoder() || codec.isAlias()) continue;
            for (String type : codec.getSupportedTypes()) {
                MediaCodecInfo.CodecCapabilities caps = codec.getCapabilitiesForType(type);
                String profiles = hdrProfiles(type, caps.profileLevels);
                if (profiles.isEmpty()) continue;
                MediaCodecInfo.VideoCapabilities v = caps.getVideoCapabilities();
                String max = v == null ? "" : ", up to " + v.getSupportedWidths().getUpper() + " x " + v.getSupportedHeights().getUpper();
                out.add(codec.getName() + ": " + profiles + max + (codec.isHardwareAccelerated() ? "" : ", software"));
            }
        }
        return out;
    }

    private static String hdrProfiles(String type, CodecProfileLevel[] levels) {
        boolean hdr10 = false, plus = false;
        String name = type.endsWith("hevc") ? "HEVC" : type.endsWith("av01") ? "AV1" : type.endsWith("vp9") ? "VP9" : null;
        if (name == null || levels == null) return "";
        for (CodecProfileLevel l : levels) {
            int p = l.profile;
            hdr10 |= name.equals("HEVC") && p == CodecProfileLevel.HEVCProfileMain10HDR10 || name.equals("AV1") && p == CodecProfileLevel.AV1ProfileMain10HDR10
                    || name.equals("VP9") && p == CodecProfileLevel.VP9Profile2HDR;
            plus |= name.equals("HEVC") && p == CodecProfileLevel.HEVCProfileMain10HDR10Plus || name.equals("AV1") && p == CodecProfileLevel.AV1ProfileMain10HDR10Plus
                    || name.equals("VP9") && p == CodecProfileLevel.VP9Profile2HDR10Plus;
        }
        return hdr10 || plus ? name + (hdr10 ? " HDR10" : "") + (plus ? " HDR10+" : "") : "";
    }

    /** The brightness slider, which any app may read. */
    static String slider(Context context) {
        int level = Settings.System.getInt(context.getContentResolver(), Settings.System.SCREEN_BRIGHTNESS, -1);
        int mode = Settings.System.getInt(context.getContentResolver(), Settings.System.SCREEN_BRIGHTNESS_MODE, -1);
        if (level < 0) return "not readable";
        return level + " of 255" + (mode == Settings.System.SCREEN_BRIGHTNESS_MODE_AUTOMATIC ? ", automatic" : "");
    }

    /** The number in a stored slider level, or -1. */
    static int level(String slider) {
        if (slider == null || !Character.isDigit(slider.charAt(0))) return -1;
        return Integer.parseInt(slider.substring(0, slider.indexOf(' ')));
    }
}
