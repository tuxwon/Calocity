// Minimal bridge to stb_truetype so Rust owns the glyph atlas and D3D11
// upload while glyph shaping stays in the vendored rasterizer.
#include <stdlib.h>
#include <string.h>
#define STB_TRUETYPE_IMPLEMENTATION
#include "stb_truetype.h"

typedef struct {
    stbtt_fontinfo info;
    float scale;
    float ascent;
    float descent;
    float line_gap;
} calo_font;

void* calo_font_create(const unsigned char* data, int len, float size) {
    if (!data || len <= 0 || !(size > 0.0f)) {
        return NULL;
    }
    int offset = stbtt_GetFontOffsetForIndex(data, 0);
    if (offset < 0) {
        return NULL;
    }
    calo_font* font = (calo_font*)calloc(1, sizeof(calo_font));
    if (!font) {
        return NULL;
    }
    if (!stbtt_InitFont(&font->info, data, offset)) {
        free(font);
        return NULL;
    }
    font->scale = stbtt_ScaleForPixelHeight(&font->info, size);
    int ascent = 0, descent = 0, gap = 0;
    stbtt_GetFontVMetrics(&font->info, &ascent, &descent, &gap);
    font->ascent = (float)ascent * font->scale;
    font->descent = (float)descent * font->scale;
    font->line_gap = (float)gap * font->scale;
    return font;
}

void calo_font_destroy(void* handle) {
    free(handle);
}

void calo_font_metrics(void* handle, float* out) {
    const calo_font* font = (const calo_font*)handle;
    if (!font || !out) {
        return;
    }
    out[0] = font->ascent;
    out[1] = font->descent;
    out[2] = font->line_gap;
}

int calo_font_has_glyph(void* handle, int cp) {
    const calo_font* font = (const calo_font*)handle;
    if (!font || cp < 0) {
        return 0;
    }
    return stbtt_FindGlyphIndex(&font->info, cp) != 0;
}

// out = { advance, x_offset, y_offset, lsb }; x_offset/y_offset are bitmap
// top-left offsets from the pen position / baseline in screen coordinates.
int calo_font_glyph(void* handle, int cp, float* out, int* width, int* height, unsigned char* pixels, int capacity) {
    calo_font* font = (calo_font*)handle;
    if (!font || cp < 0 || !width || !height) {
        return 0;
    }
    int glyph = stbtt_FindGlyphIndex(&font->info, cp);
    if (glyph == 0 && cp != ' ') {
        return 0;
    }
    int advance = 0, lsb = 0;
    stbtt_GetCodepointHMetrics(&font->info, cp, &advance, &lsb);
    int x0 = 0, y0 = 0, x1 = 0, y1 = 0;
    stbtt_GetCodepointBitmapBox(&font->info, cp, font->scale, font->scale, &x0, &y0, &x1, &y1);
    int gw = x1 - x0;
    int gh = y1 - y0;
    if (gw < 0) gw = 0;
    if (gh < 0) gh = 0;
    if (out) {
        out[0] = (float)advance * font->scale;
        out[1] = (float)x0;
        out[2] = (float)y0;
        out[3] = (float)lsb * font->scale;
    }
    *width = gw;
    *height = gh;
    if (pixels && gw > 0 && gh > 0) {
        if (gw * gh > capacity) {
            return 0;
        }
        stbtt_MakeCodepointBitmap(&font->info, pixels, gw, gh, gw, font->scale, font->scale, cp);
    }
    return 1;
}
