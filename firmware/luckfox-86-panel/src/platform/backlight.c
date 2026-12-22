#include "backlight.h"
#include "storage.h"
#include "lvgl.h"
#include <stdio.h>

static int user_pct = -1;   /* % người dùng chọn; -1 = chưa đọc */

static int clamp(int v, int lo, int hi) { return v < lo ? lo : v > hi ? hi : v; }

#ifdef APP_BOARD
#define BL_DIR "/sys/class/backlight/backlight/"
static int bl_max = 255;

static void hw_write(int pct)
{
    FILE *f = fopen(BL_DIR "brightness", "w");
    if (!f) return;
    fprintf(f, "%d\n", (pct * bl_max + 50) / 100);
    fclose(f);
}

static void hw_init(void)
{
    FILE *f = fopen(BL_DIR "max_brightness", "r");
    if (f) { if (fscanf(f, "%d", &bl_max) != 1 || bl_max <= 0) bl_max = 255; fclose(f); }
}
#else
static lv_obj_t *shade;     /* lớp phủ đen: opa = 100 - % */

static void hw_write(int pct)
{
    if (!shade) return;
    lv_obj_set_style_bg_opa(shade, (lv_opa_t)((100 - pct) * 255 / 100), 0);
    if (pct >= 100) lv_obj_add_flag(shade, LV_OBJ_FLAG_HIDDEN);
    else { lv_obj_remove_flag(shade, LV_OBJ_FLAG_HIDDEN); lv_obj_move_foreground(shade); }
}

static void hw_init(void)
{
    shade = lv_obj_create(lv_layer_sys());
    lv_obj_remove_style_all(shade);
    lv_obj_set_size(shade, 720, 720);
    lv_obj_set_style_bg_color(shade, lv_color_black(), 0);
    lv_obj_remove_flag(shade, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_SCROLLABLE);   /* chạm xuyên qua */
    lv_obj_add_flag(shade, LV_OBJ_FLAG_HIDDEN);
}
#endif

int backlight_get(void)
{
    if (user_pct < 0) user_pct = clamp(store_get_int("brightness", 100), BACKLIGHT_MIN, 100);
    return user_pct;
}

void backlight_init(void)
{
    hw_init();
    hw_write(backlight_get());
}

void backlight_set(int pct, bool save)
{
    user_pct = clamp(pct, BACKLIGHT_MIN, 100);
    hw_write(user_pct);
    if (save) store_set_int("brightness", user_pct);
}

void backlight_apply(int pct) { hw_write(clamp(pct, 0, 100)); }
