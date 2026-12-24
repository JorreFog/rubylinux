package io.github.rubylinux.hdrlab;

import android.content.Context;
import android.view.Display;
import java.util.List;

/** The text report: device model, what Android claims, and the answers. No names, accounts, serial numbers or other apps. */
final class Report {
    private Report() {}

    static String build(Context context, List<Display> screens, Results results, java.util.Map<Integer, String> vulkanFormats) {
        StringBuilder s = new StringBuilder("HDR Lab report, version 2\n\n");
        line(s, "Device", Facts.device());
        line(s, "System", Facts.system());
        s.append("\nHDR video decoders\n");
        List<String> decoders = Facts.hdrDecoders();
        if (decoders.isEmpty()) s.append("  none\n");
        for (String d : decoders) s.append("  ").append(d).append('\n');

        for (int i = 0; i < screens.size(); i++) {
            Display d = screens.get(i);
            int id = d.getDisplayId();
            s.append("\n== ").append(Facts.screenName(screens, i)).append(" ==\n");
            for (String[] f : Facts.screen(d)) line(s, f[0], f[1]);
            s.append("Vulkan window formats\n");
            for (String f : vulkanFormats.getOrDefault(id, "not checked: open Screen details first").split("\n")) s.append("    ").append(f).append('\n');
            s.append("\nNext step, from the low run: ").append(results.advice(id)).append('\n');
            for (Run run : Run.values()) {
                s.append("\n-- ").append(run.title).append(", ").append(run.slider).append(" --\n");
                boolean any = false;
                for (Route r : Route.values()) any |= route(s, results, id, run, r);
                if (!any) s.append("no answers yet\n");
            }
            s.append("\n-- Technical --\n");
            for (Route r : Route.values()) {
                if (results.note(id, r) != null) line(s, r + "  " + r.title, results.note(id, r));
                for (Card c : Card.values())
                    if (results.failure(id, c, r) != null) line(s, r + "  could not show " + c.title, results.failure(id, c, r));
            }
        }
        s.append("\nThis is what somebody saw, not proof of HDR: a good conversion to SDR can look the same. Only HDR check\n"
                + "(tools/hdrcheck, on a computer) can show whether the picture was converted on the way.\n");
        return s.toString();
    }

    /** One path in one run. False if there is nothing to say. */
    private static boolean route(StringBuilder s, Results results, int id, Run run, Route r) {
        StringBuilder answers = new StringBuilder();
        for (Question q : Question.values()) {
            Answer a = results.get(id, run, q, r);
            if (a == null) continue;
            String asked = q == Question.COMPARE ? "Looks, next to path " + (r == Route.C ? Route.A : Route.C) + "\u2026" : q.text;
            answers.append("    ").append(asked).append(' ').append(q.label(a)).append("  (slider ").append(results.answeredAt(id, run, q, r)).append(")\n");
        }
        if (answers.length() == 0) return false;
        s.append(r).append("  ").append(r.title).append(": ").append(results.verdict(id, run, r).text()).append('\n').append(answers);
        return true;
    }

    private static void line(StringBuilder s, String label, String value) { s.append(label).append(": ").append(value).append('\n'); }
}
