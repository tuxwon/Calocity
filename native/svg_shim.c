// Rasterizes an SVG document into RGBA pixels through the vendored nanosvg.
#define _CRT_SECURE_NO_WARNINGS
#define NANOSVG_IMPLEMENTATION
#define NANOSVGRAST_IMPLEMENTATION

// nanosvg parses colours with sscanf; provide the three formats it uses so the
// library does not depend on the CRT scanner.
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <stdio.h>

static int calo_hex_digit(char c) {
    if (c >= '0' && c <= '9') return c - '0';
    if (c >= 'a' && c <= 'f') return c - 'a' + 10;
    if (c >= 'A' && c <= 'F') return c - 'A' + 10;
    return -1;
}

static int calo_sscanf(const char* str, const char* fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int rc = 0;
    if (fmt && fmt[0] == '#' && str && str[0] == '#') {
        const int single = (fmt[2] == '1');
        const int digits = single ? 1 : 2;
        unsigned* r = va_arg(ap, unsigned*);
        unsigned* g = va_arg(ap, unsigned*);
        unsigned* b = va_arg(ap, unsigned*);
        unsigned v[3] = {0, 0, 0};
        const char* p = str + 1;
        int ok = 1;
        for (int i = 0; i < 3 && ok; i++) {
            for (int d = 0; d < digits; d++) {
                int h = calo_hex_digit(*p);
                if (h < 0) { ok = 0; break; }
                v[i] = v[i] * 16u + (unsigned)h;
                p++;
            }
        }
        if (ok) {
            *r = v[0]; *g = v[1]; *b = v[2];
            rc = 3;
        }
    } else if (fmt && strncmp(fmt, "rgb(", 4) == 0 && str) {
        unsigned* r = va_arg(ap, unsigned*);
        unsigned* g = va_arg(ap, unsigned*);
        unsigned* b = va_arg(ap, unsigned*);
        unsigned v[3] = {0, 0, 0};
        const char* p = str + 4;
        int ok = 1;
        for (int i = 0; i < 3 && ok; i++) {
            while (*p == ' ' || *p == '\t') p++;
            if (*p < '0' || *p > '9') { ok = 0; break; }
            while (*p >= '0' && *p <= '9') {
                v[i] = v[i] * 10u + (unsigned)(*p - '0');
                p++;
            }
            while (*p == ' ' || *p == '\t') p++;
            if (i < 2) {
                if (*p != ',') { ok = 0; break; }
                p++;
            }
        }
        if (ok) {
            *r = v[0]; *g = v[1]; *b = v[2];
            rc = 3;
        }
    }
    va_end(ap);
    return rc;
}

#define sscanf calo_sscanf
#include "nanosvg/include.hpp"

unsigned char* calo_svg_rasterize(const char* text, float scale, int* out_w, int* out_h) {
    if (!text || !(scale > 0.0f) || !out_w || !out_h) {
        return NULL;
    }
    NSVGimage* image = nsvgParse((char*)text, "px", 96.0f);
    if (!image) {
        return NULL;
    }
    int width = (int)(image->width * scale);
    int height = (int)(image->height * scale);
    if (width <= 0 || height <= 0 || width > 8192 || height > 8192) {
        nsvgDelete(image);
        return NULL;
    }
    NSVGrasterizer* rast = nsvgCreateRasterizer();
    if (!rast) {
        nsvgDelete(image);
        return NULL;
    }
    size_t bytes = (size_t)width * (size_t)height * 4u;
    unsigned char* pixels = (unsigned char*)malloc(bytes);
    if (!pixels) {
        nsvgDeleteRasterizer(rast);
        nsvgDelete(image);
        return NULL;
    }
    nsvgRasterize(rast, image, 0, 0, scale, pixels, width, height, width * 4);
    nsvgDeleteRasterizer(rast);
    nsvgDelete(image);
    *out_w = width;
    *out_h = height;
    return pixels;
}

void calo_svg_free(unsigned char* pixels) {
    free(pixels);
}
