/* Trang chọn mục để ghim vào ô vừa chạm: các mục chưa ghim, mục không vừa chỗ thì mờ và ghi lý do */
#include "home.h"
#include "lang.h"
#include "pin_grid.h"
#include "pins.h"
#include "screens.h"
#include "widgets.h"

#define DARK 0x1a1530
#define CREAM 0xfff3e2
#define OFF 0x30294f

static int target;

static void add(lv_event_t *e)
{
    pin_t p = (pin_t)(intptr_t)lv_event_get_user_data(e);
    int k = pin_place(p, target);
    if (pin_at[p] >= 0 || k < 0) return;      /* bấm hai lần liền */
    pin_set(p, k);
    pins_edit();
    home_show(PAGE_PINS);
}

static void leave(lv_event_t *e) { (void)e; home_show(PAGE_PINS); }

static void item(lv_obj_t *page, pin_t p, int n, bool fits)
{
    const pin_info_t *t = &PIN[p];
    lv_obj_t *o = box(page, 214, 130, lv_color_hex(fits ? t->color : OFF));
    lv_obj_set_pos(o, 24 + n % 3 * 229, 136 + n / 3 * 144);
    lv_obj_set_style_radius(o, 28, 0);
    lv_obj_set_style_text_color(o, lv_color_hex(fits ? DARK : CREAM), 0);
    ink(lbl(o, icon_font(fits ? 52 : 36), C_TEXT, 20, 14, icon_utf8(t->icon)));
    squeeze(ink(text_at(o, fonts_make(26), C_TEXT, 22, fits ? 109 : 82, tr(t->name))), 182);
    if (fits) {
        lv_obj_set_style_opa(o, LV_OPA_70, LV_STATE_PRESSED);
        lv_obj_add_event_cb(o, add, LV_EVENT_CLICKED, (void *)(intptr_t)p);
        return;
    }
    squeeze(ink(text_at(o, fonts_make(22), C_TEXT, 22, 111, t->h == 4 ? tr("Cần 1 cột trống") : t->h == 2 ? tr("Cần 2×2 ô trống") : tr("Cần 2 ô ngang"))), 182);
    lv_obj_set_style_text_opa(o, 153, 0);
}

static void create(lv_obj_t *root)
{
    int n = 0;
    lv_obj_t *page = box(root, 720, 720, lv_color_hex(DARK));
    lv_obj_set_style_radius(page, 0, 0);
    lv_obj_t *title = text_at(page, fonts_make(60), lv_color_hex(CREAM), 40, 91, tr("Thêm gì?"));
    lv_obj_set_style_text_letter_space(title, -2, 0);
    lv_obj_t *b = box(page, 150, 84, lv_color_hex(OFF));
    lv_obj_set_pos(b, 546, 28);
    lv_obj_set_style_radius(b, 30, 0);
    lv_obj_add_event_cb(b, leave, LV_EVENT_CLICKED, NULL);
    lv_obj_center(squeeze(lbl(b, FONT_TITLE, lv_color_hex(CREAM), 0, 0, tr("Thôi")), 126));
    for (int fits = 1; fits >= 0; fits--)
        for (int i = 0; i < PINS; i++)
            if (pin_at[i] < 0 && (pin_place(i, target) >= 0) == fits) item(page, i, n++, fits);
}

const screen_t screen_pick = { .create = create };

void pin_pick(int cell)
{
    target = cell;
    screen_open(&screen_pick);
}
