/* Màn việc cần làm: mỗi việc một dòng, chạm để đánh dấu xong; việc đã xong nằm thành chồng ở đáy, chạm chồng để xem lại.
 * Thiết kế: docs/giao-dien.md, docs/giao-dien/viec-can-lam.html */
#include "city.h"
#include "lang.h"
#include "land.h"
#include "reminder.h"
#include "screens.h"
#include "todo.h"
#include "voice.h"
#include "widgets.h"
#include <stdio.h>
#include <string.h>
#include <time.h>

#define HEAD 96                               /* phần đầu màn, đứng yên khi kéo */
#define ROW 112                               /* dòng thấp nhất */
#define DONE_ROW 104                          /* dòng trong danh sách đã xong */
#define FOOT 76                               /* phần có chữ của chồng đã xong */
#define STRIP 10                              /* mỗi việc đã xong dày thêm một lớp */
#define STRIPS 7
#define UNDO_MS 5000
#define MOVE_MS 260
#define DARK 0x1a1530
#define PINK 0xffa3bd
#define ROSE 0xee6a93
#define MINT 0x7ee0b8
#define LEAF 0x3fb487
#define PAD (city_on() ? 14 : 0)              /* ở Thành phố mỗi việc là một ô kính, chữ lùi vào trong */
#define GAP (city_on() ? 14 : 0)
#define RIGHT (690 - PAD)

typedef struct {
    int id, px, text_h;                       /* text_h: chiều cao khối chữ đã xuống dòng */
    int h, h0, h1;                            /* đang vẽ, lúc bắt đầu và lúc xong chuyển động */
    int fill, fill0, fill1;                   /* phần màu xanh đã loang, 0..256 */
    char text[TODO_TEXT + 4];
} row_t;

static lv_obj_t *page, *mic_btn;
static lv_timer_t *timer;
static row_t row[TODOS];
static int rows, ring, text_x;                /* ring: bán kính ô tròn */
static int scroll, scroll0, scroll1, pile_scroll;
static int up, up0, up1;                      /* danh sách đã xong đã kéo lên, 0..256 */
static int seen_rev;
static bool night, reviewing;                 /* reviewing: đang xem danh sách đã xong */
static uint32_t head_ink;
static struct { int y, scroll; bool moved; } finger;

/* ---- màu ---- */

static uint32_t mix(uint32_t a, uint32_t b, int pct)
{
    uint32_t out = 0;
    for (int s = 0; s <= 16; s += 8) out |= ((a >> s & 255) * (uint32_t)(100 - pct) + (b >> s & 255) * (uint32_t)pct + 50) / 100 << s;
    return out;
}

/* Ruộng bậc thang: việc là các bậc ruộng, việc đã xong là đống lúa */
static uint32_t field(int i)
{
    static const uint32_t DUSK[4] = { 0xfbe3a4, 0xf7cb5e, 0xf0b944, 0xe5a63c };
    i = i < 4 ? i : 2 + i % 2;
    return scene_screen() == SCENE_DUSK ? DUSK[i] : land()->tier[land()->light ? i : i + 3];
}

static uint32_t harvest(int i)
{
    uint32_t c = scene_screen() == SCENE_NIGHT ? 0x6f5a22 : scene_screen() == SCENE_DUSK ? 0x9a4035 : land()->ripe;
    return scene_mix(c, 0, i % 2 * 8);
}

static uint32_t open_ink(void) { return city_on() ? 0xffffff : land_on() ? land()->light ? LAND_DARK : land()->ink : night ? PINK : DARK; }
static uint32_t done_ink(void) { return city_on() ? 0xffffff : land_on() ? scene_screen() == SCENE_NIGHT || scene_screen() == SCENE_DUSK ? land()->ink : LAND_DARK : night ? MINT : DARK; }
static uint32_t row_bg(int i) { if (land_on()) return field(i); i = LV_MIN(i, 5); return night ? mix(0, ROSE, 5 + i * 3) : mix(PINK, ROSE, i * 17); }
static uint32_t done_bg(int i) { return land_on() ? harvest(i) : night ? mix(0, LEAF, 20 + i % 2 * 9) : mix(MINT, LEAF, i % 2 * 40); }

/* ---- bố cục ---- */

static int done_count(void) { return todo_count - todo_open; }
static int foot(void) { return done_count() ? FOOT + LV_MIN(done_count(), STRIPS) * STRIP : 0; }
static int room(void) { return 720 - HEAD - foot(); }
static int width(const char *t, int px) { return lv_text_get_width(t, lv_strlen(t), fonts_make(px), 0); }
static int spacing(int px) { return px > 60 ? -px * 3 / 100 : 0; }

/* Tự xuống dòng ở dấu cách: LVGL ngắt cả sau dấu phẩy, để lại dấu cách ở đầu dòng sau */
static void wrap(char *t, int px, int w)
{
    char *line = t, *space = NULL;
    for (char *c = t;; c++) {
        if (*c && *c != ' ') continue;
        char end = *c;
        *c = 0;
        bool over = space && width(line, px) > w;
        *c = end;
        if (over) { *space = '\n'; line = space + 1; }
        if (!end) return;
        space = c;
    }
}

static int text_height(const char *text, int px, int w)
{
    char t[TODO_TEXT + 4];
    lv_point_t p;
    strcpy(t, text);
    wrap(t, px, w);
    lv_text_get_size(&p, t, fonts_make(px), spacing(px), 0, w, LV_TEXT_FLAG_NONE);
    return p.y;
}

/* Bỏ bớt chữ ở cuối rồi thêm dấu ba chấm, tới khi khối chữ rộng w không cao quá h */
static void shorten(char *t, int px, int w, int h)
{
    size_t n = strlen(t);
    while (n && text_height(t, px, w) > h) {
        do n--; while (n && ((unsigned char)t[n] & 0xC0) == 0x80);
        while (n && t[n - 1] == ' ') n--;
        strcpy(t + n, "...");
    }
}

/* Từ rộng nhất phải nằm gọn trong một dòng, kẻo bị bẻ giữa chữ */
static bool words_fit(const char *t, int px, int w)
{
    char word[TODO_TEXT];
    while (*t) {
        size_t n = strcspn(t, " ");
        memcpy(word, t, n);
        word[n] = 0;
        if (width(word, px) > w) return false;
        t += n + strspn(t + n, " ");
    }
    return true;
}

/* Ít việc thì chia đều chiều cao và dùng chữ lớn; từ bốn việc thì mỗi dòng cao vừa chữ, thừa chỗ mới giãn ra */
static void layout(void)
{
    static const struct { int ring, px[5]; } LOOK[] = { { 44, { 112, 96, 72, 56, 42 } }, { 36, { 72, 56, 42 } }, { 32, { 56, 42, 36 } }, { 26, { 36 } } };
    int n = LV_MAX(todo_open, 1), kind = LV_MIN(n, 4) - 1, even = room() / n, sum = 0;
    time_t now = time(NULL);
    struct tm tm;
    localtime_r(&now, &tm);
    night = tm.tm_year + 1900 >= 2024 && reminder_night(tm.tm_hour);
    seen_rev = todo_rev;
    rows = todo_open;
    ring = LOOK[kind].ring;
    text_x = 34 + PAD + 2 * ring + 26;
    for (int i = 0; i < rows; i++) {
        row_t *r = &row[i];
        const int *px = LOOK[kind].px;
        int w = RIGHT - text_x;
        strcpy(r->text, todo[i].text);
        while (px < &LOOK[kind].px[4] && px[1] && (!words_fit(r->text, *px, w) || text_height(r->text, *px, w) > even - GAP - 28)) px++;
        r->px = *px;
        shorten(r->text, r->px, w, kind == 3 ? 3 * fonts_make(r->px)->line_height : even - GAP - 28);
        r->text_h = text_height(r->text, r->px, w);
        wrap(r->text, r->px, w);
        r->h1 = kind == 3 ? LV_MAX(ROW, r->text_h + 32 + GAP) : even;
        r->fill1 = todo[i].ticked ? 256 : 0;
        r->id = todo[i].id;
        sum += r->h1;
    }
    for (int i = 0; i < rows; i++) {          /* chia phần thừa sao cho tổng vừa khít */
        int share = LV_MAX(room() - sum, 0) / (rows - i);
        row[i].h1 += share;
        sum += share;
    }
    up1 = reviewing ? 256 : 0;
    scroll1 = LV_CLAMP(0, scroll, LV_MAX(sum - room(), 0));
    pile_scroll = LV_CLAMP(0, pile_scroll, LV_MAX(done_count() * DONE_ROW - (720 - HEAD), 0));
}

static int max_scroll(void)
{
    if (reviewing) return LV_MAX(done_count() * DONE_ROW - (720 - HEAD), 0);
    int sum = 0;
    for (int i = 0; i < rows; i++) sum += row[i].h;
    return LV_MAX(sum - room(), 0);
}

/* ---- vẽ ---- */

static void rect(lv_layer_t *l, int x, int y, int w, int h, int radius, uint32_t color)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_color = lv_color_hex(color);
    d.radius = radius;
    lv_area_t a = { x, y, x + w - 1, y + h - 1 };
    if (w > 0 && h > 0) lv_draw_rect(l, &d, &a);
}

static void disc(lv_layer_t *l, int x, int y, int r, uint32_t color) { rect(l, x - r, y - r, 2 * r, 2 * r, LV_RADIUS_CIRCLE, color); }

static void circle(lv_layer_t *l, int x, int y, int r, int thick, uint32_t color)
{
    lv_draw_rect_dsc_t d;
    lv_draw_rect_dsc_init(&d);
    d.bg_opa = 0;
    d.border_color = lv_color_hex(color);
    d.border_width = thick;
    d.radius = LV_RADIUS_CIRCLE;
    lv_area_t a = { x - r, y - r, x + r - 1, y + r - 1 };
    lv_draw_rect(l, &d, &a);
}

/* Đường gấp khúc ba điểm quanh (x, y); font icon không có dấu tích trơn */
static void stroke(lv_layer_t *l, int x, int y, int size, int thick, uint32_t color, const int p[6])
{
    lv_draw_line_dsc_t d;
    lv_draw_line_dsc_init(&d);
    d.color = lv_color_hex(color);
    d.width = thick;
    d.round_start = d.round_end = 1;
    for (int k = 0; k < 4; k += 2) {
        d.p1 = (lv_point_precise_t){ x + size * p[k] / 100, y + size * p[k + 1] / 100 };
        d.p2 = (lv_point_precise_t){ x + size * p[k + 2] / 100, y + size * p[k + 3] / 100 };
        lv_draw_line(l, &d);
    }
}

static void tick_mark(lv_layer_t *l, int x, int y, int size, int thick, uint32_t color) { stroke(l, x, y, size, thick, color, (int[]){ -46, 2, -14, 34, 46, -30 }); }

/* Khối chữ rộng w, mép trên ở y */
static void block(lv_layer_t *l, const char *t, int x, int y, int w, int px, uint32_t color)
{
    lv_draw_label_dsc_t d;
    lv_draw_label_dsc_init(&d);
    d.font = fonts_make(px);
    d.color = lv_color_hex(color);
    d.text = t;
    d.text_local = 1;
    d.letter_space = spacing(px);
    lv_area_t a = { x, y, x + w - 1, y + 719 };
    lv_draw_label(l, &d, &a);
}

static void word(lv_layer_t *l, const char *t, int x, int baseline, int px, uint32_t color)
{
    lv_font_t *f = fonts_make(px);
    block(l, t, x, baseline - (f->line_height - f->base_line), 1440, px, color);
}

static void word_right(lv_layer_t *l, const char *t, int right, int baseline, int px, uint32_t color) { word(l, t, right - width(t, px), baseline, px, color); }

static void draw_row(lv_layer_t *l, int i, int y)
{
    const row_t *r = &row[i];
    int mid = y + (r->h - GAP) / 2, x = 34 + PAD + ring;
    if (city_on()) city_pane(l, 24, y, 672, r->h - GAP, 28, r->fill > 128 ? MINT : PINK, false);
    else {
        rect(l, 0, y, 720, r->h, 0, row_bg(i));
        if (r->fill >= 250) rect(l, 0, y, 720, r->h, 0, done_bg(0));
        else if (r->fill) disc(l, x, mid, (720 - x + r->h / 4) * r->fill / 256, done_bg(0));
    }
    if (!todo[i].ticked) {
        circle(l, x, mid, ring, 6, open_ink());
        block(l, r->text, text_x, mid - r->text_h / 2, RIGHT - text_x, r->px, open_ink());
        return;
    }
    char t[TODO_TEXT + 4];
    int px = LV_MIN(r->px, 42), line = fonts_make(px)->line_height;
    strcpy(t, todo[i].text);
    shorten(t, px, 456 - PAD - text_x, line);
    disc(l, x, mid, ring, city_on() ? MINT : done_ink());
    tick_mark(l, x, mid, ring, LV_MAX(ring / 6, 5), city_on() ? DARK : done_bg(0));
    block(l, t, text_x, mid - line / 2, 456 - PAD - text_x, px, done_ink());
    rect(l, 476 - PAD, mid - 36, 210, 72, 26, done_ink());
    const char *undo = tr("Hoàn tác");
    word(l, undo, 581 - PAD - width(undo, 30) / 2, mid + 11, 30, city_on() ? DARK : land_on() ? done_bg(0) : night ? 0 : MINT);
}

/* Chưa có việc nào, hoặc đã xong hết */
static void draw_blank(lv_layer_t *l)
{
    bool all = done_count();
    bool black = night && !land_on();
    uint32_t bg = land_on() ? all ? done_bg(0) : row_bg(0) : night ? 0 : all ? MINT : PINK, deep = land_on() ? row_bg(3) : all ? LEAF : ROSE, text = all ? done_ink() : open_ink(), sub = mix(text, bg, 25);
    int y = all ? 430 : 620;
    char n[40];
    if (city_on()) sub = 0xd5dae4;
    else rect(l, 0, 0, 720, 720, 0, bg);
    if (city_on()) for (int k = 0; k < 3; k++) circle(l, 560, y, (int[]){ 390, 280, 175 }[k], 3, scene_mix(0x3a4050, all ? MINT : PINK, 20 + k * 30));
    else for (int k = 0; k < 3; k++) disc(l, 560, y, (int[]){ 390, 280, 175 }[k], mix(bg, deep, black ? 8 + k * 6 : (int[]){ 20, 42, 70 }[k]));
    if (all) {
        tick_mark(l, 560, y, 170, 24, text);
        word(l, tr("Xong hết"), 34, 196, 88, text);
        word(l, tr("rồi"), 34, 288, 88, text);
        snprintf(n, sizeof(n), tr_n("%d việc hôm nay", done_count()), done_count());
        word(l, n, 38, 348, 30, sub);
        return;
    }
    circle(l, 560, y, 93, 22, text);
    word(l, tr("Chưa có"), 34, 196, 88, text);
    word(l, tr("việc gì"), 34, 288, 88, text);
    word(l, voice_wake_enabled() ? tr("Nói “Alexa” rồi bảo") : tr("Chạm micro rồi nói"), 38, 356, 30, sub);
    word(l, tr("“thêm mua sữa vào"), 38, 404, 36, text);
    word(l, tr("việc cần làm”"), 38, 448, 36, text);
}

/* Thành phố: vẽ lại nền sau phần đầu màn để che các ô vừa cuộn lên */
static void back_strip(lv_layer_t *l, int y)
{
    lv_area_t old = l->_clip_area;
    l->_clip_area.y1 = LV_MAX(old.y1, y);
    l->_clip_area.y2 = LV_MIN(old.y2, y + HEAD - 5);
    if (l->_clip_area.y1 <= l->_clip_area.y2) city_draw(l);
    l->_clip_area = old;
}

/* Chồng đã xong ở đáy; việc mới nhất nằm trên cùng */
static void draw_pile(lv_layer_t *l)
{
    int n = done_count(), strips = LV_MIN(n, STRIPS), top = (720 - foot()) * (256 - up) / 256;
    char t[TODO_TEXT + 4];
    if (up < 256) {
        if (city_on()) city_pane(l, 24, top, 672, 708 - (720 - foot()), 28, MINT, false);
        for (int i = 1; i < strips && city_on(); i++) city_shade(l, 52, top + i * STRIP, 616, 2, 0xffffff, 14);
        for (int i = 0; i < strips && !city_on(); i++) rect(l, 0, top + i * STRIP, 720, i == strips - 1 ? 720 : STRIP, 0, done_bg(strips - 1 - i));
        if (land_on() && todo_open) land_edge(l, 0, top, 0, done_bg(strips - 1), land()->bank);
        if (todo_open) {
            tick_mark(l, 52, 682, 26, 4, done_ink());
            snprintf(t, sizeof(t), tr_n("Đã xong %d việc", n), n);
        }
        word(l, todo_open ? t : tr("Xem lại"), todo_open ? 92 : 36, 693, 28, done_ink());
        stroke(l, 668, 683, 22, 4, done_ink(), (int[]){ -40, 20, 0, -20, 40, 20 });
    }
    if (!up) return;
    lv_area_t old = l->_clip_area;
    l->_clip_area.y1 = LV_MAX(old.y1, top);
    if (l->_clip_area.y1 <= l->_clip_area.y2) {
        if (city_on()) city_draw(l);
        else rect(l, 0, top, 720, 720, 0, done_bg(n));
        for (int i = 0; i < n; i++) {
            int y = top + HEAD + i * DONE_ROW - pile_scroll;
            if (y > l->_clip_area.y2 || y + DONE_ROW <= l->_clip_area.y1) continue;
            const char *again = tr("Làm lại");
            if (city_on()) city_pane(l, 24, y, 672, DONE_ROW - 10, 28, MINT, false);
            else rect(l, 0, y, 720, DONE_ROW, 0, done_bg(n - 1 - i));
            y -= city_on() ? 5 : 0;
            tick_mark(l, 60 + PAD, y + 52, 34, 5, done_ink());
            strcpy(t, todo[todo_open + i].text);
            int w = 686 - 2 * PAD - width(again, 26) - 24 - 112, line = fonts_make(34)->line_height;
            shorten(t, 34, w, line);
            block(l, t, 112 + PAD, y + 52 - line / 2, w, 34, done_ink());
            word_right(l, again, 686 - PAD, y + 62, 26, done_ink());
        }
        if (city_on()) back_strip(l, top); else rect(l, 0, top, 720, HEAD, 0, done_bg(n));
        word(l, tr("Đã xong"), 92, top + 61, 30, done_ink());
        snprintf(t, sizeof(t), tr_n("%d việc hôm nay", n), n);
        word(l, t, 92 + width(tr("Đã xong"), 30) + 16, top + 61, 24, done_ink());
    }
    l->_clip_area = old;
}

static void draw(lv_event_t *e)
{
    lv_layer_t *l = lv_event_get_layer(e);
    int y = HEAD - scroll;
    lv_area_t old = l->_clip_area;
    if (up < 256) {
        if (!rows) draw_blank(l);
        for (int i = 0; i < rows; i++) {
            int h = row[i].h;
            l->_clip_area.y1 = LV_MAX(old.y1, y);
            l->_clip_area.y2 = LV_MIN(old.y2, y + h - 1);
            if (city_on() && done_count()) l->_clip_area.y2 = LV_MIN(l->_clip_area.y2, 720 - foot() - 6);        /* chồng đã xong là kính, không che được dòng nằm dưới */
            if (l->_clip_area.y1 <= l->_clip_area.y2) draw_row(l, i, y);
            y += h;
        }
        l->_clip_area = old;
        if (land_on()) {
            int at = HEAD - scroll;
            for (int i = 1; i < rows; i++) {
                at += row[i - 1].h;
                land_edge(l, 0, at, i, row[i].fill >= 250 ? done_bg(0) : row_bg(i), land()->bank);
            }
        }
        if (rows && city_on()) { if (scroll > 0) back_strip(l, 0); }
        else if (rows) {
            if (y < 720) rect(l, 0, y, 720, 720 - y, 0, row_bg(rows - 1));       /* đang chuyển động, các dòng chưa giãn kín */
            rect(l, 0, 0, 720, HEAD, 0, row_bg(0));
        }
        word(l, tr("Việc cần làm"), 92, 61, 30, rows || !done_count() ? open_ink() : done_ink());
        if (todo_left()) {
            char n[24];
            snprintf(n, sizeof(n), tr_n("còn %d việc", todo_left()), todo_left());
            word(l, n, 92 + width(tr("Việc cần làm"), 30) + 16, 61, 24, city_on() ? 0xd5dae4 : mix(open_ink(), row_bg(0), 25));
        }
    }
    if (done_count()) draw_pile(l);
}

/* Vẽ lại; hai nút ở đầu màn lấy màu chữ của phần nằm sau chúng */
static void redraw(void)
{
    uint32_t c = up > 128 || (!rows && done_count()) ? done_ink() : open_ink();
    if (c != head_ink) { head_ink = c; lv_obj_set_style_text_color(page, lv_color_hex(c), 0); }
    lv_obj_invalidate(page);
}

/* ---- chuyển động ---- */

static void step(void *var, int32_t v)
{
    (void)var;
    for (int i = 0; i < rows; i++) {
        row_t *r = &row[i];
        r->h = r->h0 + (r->h1 - r->h0) * v / 256;
        r->fill = r->fill0 + (r->fill1 - r->fill0) * v / 256;
    }
    scroll = scroll0 + (scroll1 - scroll0) * v / 256;
    up = up0 + (up1 - up0) * v / 256;
    redraw();
}

/* Đưa mọi thứ từ chỗ đang đứng tới bố cục mới */
static void move(void)
{
    layout();
    for (int i = 0; i < rows; i++) { row[i].h0 = row[i].h; row[i].fill0 = row[i].fill; }
    scroll0 = scroll;
    up0 = up;
    animate(page, step, 0, 256, MOVE_MS);
}

/* Danh sách đổi từ bên ngoài thì vẽ thẳng bố cục mới */
static void settle(void)
{
    lv_anim_delete(page, step);
    layout();
    for (int i = 0; i < rows; i++) { row[i].h = row[i].h1; row[i].fill = row[i].fill1; }
    scroll = scroll1;
    up = up1;
    redraw();
}

/* ---- thao tác ---- */

static void back(lv_event_t *e)
{
    (void)e;
    if (!reviewing) { screen_open(&screen_home); return; }
    reviewing = false;
    move();
}

static void finish(int i)
{
    todo_finish(i);
    memmove(&row[i], &row[i + 1], sizeof(row[0]) * (size_t)(rows - i - 1));
    move();
}

static void tap(int x, int y)
{
    if (reviewing) {
        int i = (y - HEAD + pile_scroll) / DONE_ROW;
        if (i >= done_count()) return;
        i = todo_redo(todo_open + i);
        row[i] = (row_t){ .h = 0 };
        if (!done_count()) reviewing = false;
        move();
        return;
    }
    if (y >= 720 - foot()) {
        reviewing = true;
        pile_scroll = 0;
        move();
        return;
    }
    int top = HEAD - scroll, i = 0;
    while (i < rows && y >= top + row[i].h) top += row[i++].h;
    if (i == rows || (todo[i].ticked && x < 456)) return;
    todo_tick(i, todo[i].ticked ? 0 : lv_tick_get() | 1);
    move();
}

static void touch(lv_event_t *e)
{
    lv_point_t p;
    lv_event_code_t code = lv_event_get_code(e);
    if (code != LV_EVENT_PRESSED && code != LV_EVENT_PRESSING && code != LV_EVENT_CLICKED) return;
    lv_indev_get_point(lv_indev_active(), &p);
    if (code == LV_EVENT_PRESSED) { finger.y = p.y; finger.moved = false; }
    if (code == LV_EVENT_CLICKED && !finger.moved && !lv_anim_get(page, step) && seen_rev == todo_rev) tap(p.x, p.y);      /* danh sách vừa đổi từ nơi khác: hàng đang vẽ chưa khớp */
    if (code != LV_EVENT_PRESSING) return;
    int *now = reviewing ? &pile_scroll : &scroll;
    if (!finger.moved) {
        if (LV_ABS(p.y - finger.y) <= 12 || lv_anim_get(page, step)) return;
        finger.moved = true;
        finger.scroll = *now;
    }
    int to = LV_CLAMP(0, finger.scroll + finger.y - p.y, max_scroll());
    if (to != *now) { *now = to; redraw(); }
}

static void tick(lv_timer_t *t)
{
    (void)t;
    todo_tidy();
    if (seen_rev != todo_rev) {               /* trợ lý hay trang web vừa sửa, hoặc vừa sang ngày mới */
        if (!done_count()) reviewing = false;
        bool added = todo_open > rows;
        settle();
        if (added && max_scroll()) { scroll = max_scroll(); redraw(); }          /* việc mới nằm cuối */
    }
    if (!finger_down() && !lv_anim_get(page, step))
        for (int i = 0; i < rows; i++) if (todo[i].ticked && lv_tick_elaps(todo[i].ticked) >= UNDO_MS) { finish(i); break; }
    bool shown = !lv_obj_has_flag(mic_btn, LV_OBJ_FLAG_HIDDEN);
    if (wake_mic_update(mic_btn) != shown) redraw();         /* màn trống đổi câu hướng dẫn theo */
}

static void create(lv_obj_t *root)
{
    reviewing = false;
    scroll = pile_scroll = 0;
    head_ink = 0;
    todo_tidy();
    if (city_on()) city_back(root, (city_t){ .side = true });
    page = box(root, 720, 720, lv_color_black());
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_set_style_bg_opa(page, 0, 0);
    lv_obj_add_event_cb(page, draw, LV_EVENT_DRAW_MAIN, NULL);
    lv_obj_t *hit = box(page, 720, 720 - HEAD, lv_color_black());
    lv_obj_set_style_bg_opa(hit, 0, 0);
    lv_obj_set_y(hit, HEAD);
    lv_obj_add_event_cb(hit, touch, LV_EVENT_ALL, NULL);
    header_btn(page, 8, 8, "chevron-left", back);
    mic_btn = wake_mic(page, 624);
    lv_obj_set_y(mic_btn, 8);
    settle();
    timer = lv_timer_create(tick, 100, NULL);
}

static void destroy(void)
{
    lv_timer_delete(timer);
    for (int i = todo_open - 1; i >= 0; i--) if (todo[i].ticked) todo_finish(i);       /* rời màn thì vẫn tính là xong */
}

const screen_t screen_todo = { .create = create, .destroy = destroy, .ring = { ROSE, PINK } };
