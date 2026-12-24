// Writes a test card, exactly as the library draws it, as raw float RGB (nonlinear BT.2020 PQ).
//   render_card <pattern 0-5> <parameter> <width> <height>  > card.raw
// Used to make HDR Lab's video clips, so that every path shows the same picture.
#include "fake_android.h"
#include "hdrpresent.h"
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    if (argc != 5) return fprintf(stderr, "usage: render_card pattern parameter width height\n"), 2;
    ANativeWindow w;
    w.width = (uint32_t)atoi(argv[3]);
    w.height = (uint32_t)atoi(argv[4]);
    const hp_config c = {HP_OUTPUT_HDR10, 1, 1, 203, 0, 0, 0};
    hp_renderer *r;
    if (hp_create(&w, &c, &r) || hp_draw_pattern(r, (hp_pattern)atoi(argv[1]), (float)atof(argv[2])))
        return fprintf(stderr, "%s\n", hp_last_error()), 1;
    for (size_t i = 0; i < w.exact.size(); i += 4) fwrite(&w.exact[i], sizeof(float), 3, stdout);
    hp_destroy(r);
    return 0;
}
