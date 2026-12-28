#include "lang_switch.h"
#include "city.h"
#include "land.h"
#include "lang.h"
#include "screens.h"
#include "widgets.h"

#define DARK 0x1a1530
#define CREAM 0xfff3e2
#define H 60

static void change(lv_event_t *e)
{
    (void)e;
    lang_set(lang_get() == LANG_VI ? LANG_EN : LANG_VI);
    screen_reload();
}

void lang_switch(lv_obj_t *p, int x, int y)
{
    static const char *const NAME[] = { [LANG_VI] = "VI", [LANG_EN] = "EN" };
    lv_obj_t *b = box(p, LANG_SWITCH_W, H, lv_color_hex(land_on() ? land()->tier[7] : city_on() ? 0x0f1626 : DARK));
    lv_obj_set_pos(b, x, y);
    lv_obj_set_style_radius(b, H / 2, 0);
    lv_obj_set_style_border_width(b, 2, 0);
    lv_obj_set_style_border_color(b, lv_color_hex(CREAM), 0);
    lv_obj_set_style_border_opa(b, 77, 0);
    lv_obj_set_style_opa(b, LV_OPA_70, LV_STATE_PRESSED);
    lv_obj_set_ext_click_area(b, 12);
    lv_obj_add_event_cb(b, change, LV_EVENT_CLICKED, NULL);
    for (int i = 0; i < 2; i++) {
        bool on = (int)lang_get() == i;
        lv_obj_t *half = box(b, LANG_SWITCH_W / 2 - 6, H - 12, lv_color_hex(land_on() ? land()->ripe : CREAM));
        lv_obj_align(half, i ? LV_ALIGN_RIGHT_MID : LV_ALIGN_LEFT_MID, i ? -4 : 4, 0);
        lv_obj_set_style_radius(half, H / 2 - 6, 0);
        lv_obj_set_style_bg_opa(half, on ? LV_OPA_COVER : 0, 0);
        lv_obj_remove_flag(half, LV_OBJ_FLAG_CLICKABLE);
        lv_obj_center(lbl(half, fonts_make(26), lv_color_hex(on ? DARK : CREAM), 0, 0, NAME[i]));
    }
}
