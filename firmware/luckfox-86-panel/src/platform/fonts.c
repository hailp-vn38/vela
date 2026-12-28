#include "fonts.h"
#include "storage.h"

extern const unsigned char font_ttf_data[];
extern const size_t font_ttf_size;

lv_font_t *FONT_SMALL, *FONT_BODY, *FONT_TITLE;

/* Bọc font TTF: chữ Hàn, Hoa, Nhật, emoji (hay có trong tên bài hát) và vùng Private Use (LV_SYMBOL_* = U+F000..F8FF) trả về "không có"
 * ngay để LVGL dùng font fallback; tránh tiny_ttf in "cache not allocated" mỗi lần vẽ. */
static bool (*ttf_get_dsc)(const lv_font_t *, lv_font_glyph_dsc_t *, uint32_t, uint32_t);

static bool get_dsc(const lv_font_t *f, lv_font_glyph_dsc_t *out, uint32_t cp, uint32_t next)
{
    if ((cp >= 0x2E80 && cp <= 0xF8FF) || cp >= 0x10000) return false;   /* Montserrat không có: sang fallback */
    return ttf_get_dsc(f, out, cp, next);
}

/* ---- font icon MDI (fonts/mdi-subset.ttf, mã U+F0000 trở lên) ---- */
#include "icons.h"
extern const unsigned char icon_ttf_data[];
extern const size_t icon_ttf_size;
static bool (*icon_get_dsc)(const lv_font_t *, lv_font_glyph_dsc_t *, uint32_t, uint32_t);
static bool icon_dsc(const lv_font_t *f, lv_font_glyph_dsc_t *out, uint32_t cp, uint32_t next)
{
    if (cp < 0xF0000) return false;             /* không phải icon MDI: sang fallback (ký hiệu LVGL) */
    return icon_get_dsc(f, out, cp, next);
}

static const lv_font_t *builtin_for(int px)
{
    return px <= 20 ? &lv_font_montserrat_20 : px <= 24 ? &lv_font_montserrat_24 : px <= 28 ? &lv_font_montserrat_28
         : px <= 40 ? &lv_font_montserrat_40 : &lv_font_montserrat_48;
}

lv_font_t *icon_font(int px)
{
    static struct { int px; lv_font_t *f; } cache[64];
    for (int i = 0; i < 64; i++) if (cache[i].px == px) return cache[i].f;
    lv_font_t *f = lv_tiny_ttf_create_data(icon_ttf_data, icon_ttf_size, px);
    if (!f) return (lv_font_t *)builtin_for(px);
    icon_get_dsc = f->get_glyph_dsc;
    f->get_glyph_dsc = icon_dsc;
    f->fallback = builtin_for(px);
    for (int i = 0; i < 64; i++) if (!cache[i].px) { cache[i].px = px; cache[i].f = f; break; }
    return f;
}

static lv_font_t *make(int size, const lv_font_t *fallback)
{
    lv_font_t *f = lv_tiny_ttf_create_data(font_ttf_data, font_ttf_size, size);
    if (!f) { LV_LOG_WARN("tiny_ttf lỗi, dùng font dựng sẵn"); return (lv_font_t *)fallback; }
    ttf_get_dsc = f->get_glyph_dsc;
    f->get_glyph_dsc = get_dsc;
    (void)fallback;
    f->fallback = icon_font(size);   /* chữ -> icon MDI cùng cỡ -> ký hiệu LVGL (fallback của font icon) */
    return f;
}

#define SIZES 96                              /* đủ cho mọi cỡ của cả bốn mức */
static struct { int px; lv_font_t *f; } cache[SIZES];
static text_size_t size;

static void use_size(void)
{
    FONT_SMALL = fonts_make(20);
    FONT_BODY  = fonts_make(24);
    FONT_TITLE = fonts_make(30);
}

void fonts_init(void)
{
    int s = store_get_int("text_size", TEXT_NORMAL);
    size = s >= 0 && s < TEXT_SIZES ? (text_size_t)s : TEXT_NORMAL;
    use_size();
}

text_size_t text_size(void) { return size; }

void text_size_set(text_size_t s)
{
    size = s;
    store_set_int("text_size", s);
    use_size();
}

int text_px(int px)
{
    static const int PCT[TEXT_SIZES] = { [TEXT_SMALL] = 88, [TEXT_NORMAL] = 100, [TEXT_LARGE] = 112, [TEXT_LARGEST] = 125 };       /* chữ trên 30 px chỉ thêm bớt bằng chữ 30 px */
    int part = LV_MIN(px, 30);
    return px > 60 ? px : px - part + (part * PCT[size] + 50) / 100;
}

lv_font_t *fonts_make(int px) { return fonts_exact(text_px(px)); }

lv_font_t *fonts_exact(int px)
{
    int i = 0;
    while (i < SIZES - 1 && cache[i].px && cache[i].px != px) i++;
    if (cache[i].px != px) { cache[i].px = px; cache[i].f = make(px, &lv_font_montserrat_40); }
    return cache[i].f;
}

int fonts_px(const lv_font_t *f)
{
    int i = 0;
    while (i < SIZES - 1 && cache[i].f != f) i++;
    return cache[i].px;
}
