/* Báo nối hỏng và mất loa Bluetooth: cùng kiểu sóng đỏ với fault.h, có hai nút. Nằm dưới lớp thoại và lời nhắc */
#include "fault.h"
#include "lang.h"
#include "music_data.h"
#include "screens.h"
#include "speakers.h"
#include "stage.h"
#include "widgets.h"

#define STAY_MS 60000

static lv_obj_t *cover, *wave;
static speaker_trouble_t shown;
static uint32_t shown_at;

static void set_y(void *o, int32_t y) { lv_obj_set_y(o, y); }
static void close_wave(lv_event_t *e) { (void)e; speakers_clear_trouble(false); }

static void retry(lv_event_t *e)
{
    (void)e;
    speakers_link(speakers()->troubled);
    if (!screen_is(&screen_speaker) && !screen_is(&screen_music)) screen_open(&screen_speaker);      /* màn nhạc tự ghi "Đang nối" */
}

static void on_panel(lv_event_t *e)
{
    (void)e;
    speakers_clear_trouble(true);
    if (screen_is(&screen_speaker)) screen_back();
}

static void button(int x, bool main, const char *text, lv_event_cb_t cb)
{
    lv_obj_t *b = stage_button(wave, x, 600 - FAULT_HIGH, 330, 96, main ? STAGE_INK : lv_color_hex(0x7d2430), cb);
    lv_obj_set_style_radius(b, 28, 0);
    lv_obj_center(lbl(b, fonts_make(28), main ? lv_color_hex(0x1a1530) : STAGE_INK, 0, 0, text));
}

static void open_wave(void)
{
    char text[160];
    const char *who = speaker_at(speakers()->troubled)->name;
    bool lost = shown == SPEAKER_LOST;
    if (!lost) lv_snprintf(text, sizeof(text), tr("%s chưa sẵn sàng. Giữ nút Bluetooth trên loa đến khi đèn nháy."), who);
    else lv_snprintf(text, sizeof(text), music_now()->on ? tr("%s đã ngắt, nhạc đang tạm dừng.") : tr("%s đã ngắt."), who);
    lv_anim_delete(wave, set_y);
    lv_obj_clean(cover);
    wave = fault_wave(cover, FAULT_HIGH, "speaker-off", lost ? tr("Mất loa Bluetooth") : tr("Không nối được loa"), text);
    if (lost) { button(24, true, tr("Phát ở panel"), on_panel); button(366, false, tr("Nối lại"), retry); }
    else { button(24, true, tr("Thử lại"), retry); button(366, false, tr("Chọn loa khác"), close_wave); }
    show(cover, true);
    lv_anim_set_path_cb(animate(wave, set_y, 720, FAULT_HIGH, 600), lv_anim_path_ease_out);
    shown_at = lv_tick_get();
    screensaver_hide();
}

static void tick(lv_timer_t *t)
{
    (void)t;
    speaker_trouble_t now = speakers()->trouble;
    if (now != shown) {
        shown = now;
        if (now != SPEAKER_FINE) { open_wave(); return; }
        lv_anim_delete(wave, set_y);
        lv_obj_clean(cover);
        show(cover, false);
    }
    if (shown == SPEAKER_FINE) return;
    lv_display_trigger_activity(NULL);
    if (lv_tick_elaps(shown_at) > STAY_MS) close_wave(NULL);
}

void speaker_wave_init(void)
{
    cover = box(lv_layer_top(), 720, 720, lv_color_hex(0x0b0920));
    lv_obj_set_style_radius(cover, 0, 0);
    lv_obj_set_style_bg_opa(cover, 168, 0);
    lv_obj_add_flag(cover, LV_OBJ_FLAG_HIDDEN);
    lv_obj_add_event_cb(cover, close_wave, LV_EVENT_CLICKED, NULL);
    lv_timer_create(tick, 50, NULL);
}
