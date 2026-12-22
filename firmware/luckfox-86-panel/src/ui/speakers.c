#include "speakers.h"
#include "home_data.h"
#include <string.h>

#define FIRST_MS 1500                         /* demo: loa đầu tiên hiện ra, rồi cứ NEXT_MS thêm một loa */
#define NEXT_MS 600
#define FIND_MS 7000
#define LINK_MS 2600
#define LOST_MS 3000
#define COUNT 8

static speaker_t device[COUNT] = {
    { "JBL Flip 6", true }, { "Loa bếp" }, { "SRS-XB13" }, { "Soundcore Motion Boom Plus" }, { "Marshall Emberton II" },
    { "Loa phòng ngủ", true }, { "Galaxy Home Mini" }, { "BT-Speaker 4A7C" },
};
static speakers_t now = { .linking = -1, .on = -1, .volume = 60 };
static uint32_t version = 1, find_at, link_at, on_at;
static bool nobody, losing, refused, held;    /* refused: "Loa bếp" đã từ chối một lần; held: nhạc dừng vì mất loa */

const speakers_t *speakers(void) { return &now; }
const speaker_t *speaker_at(int i) { return &device[i]; }
uint32_t speakers_version(void) { return version; }

static void trouble(speaker_trouble_t what, int i)
{
    now.trouble = what;
    now.troubled = i;
    version++;
}

/* Phát tiếp nhạc đã dừng vì mất loa, trừ khi người dùng đã tự bấm phát */
static void resume(void)
{
    if (held && home_data.music.paused) music_command(MUSIC_PAUSE, 0);
    held = false;
}

static void tick(lv_timer_t *t)
{
    (void)t;
    if (now.finding) {
        int ms = (int)lv_tick_elaps(find_at), n = nobody || ms < FIRST_MS ? 0 : LV_MIN((ms - FIRST_MS) / NEXT_MS + 1, COUNT);
        if (n > now.count) { now.count = n; version++; }
        if (ms >= FIND_MS) { now.finding = nobody = false; version++; }
    }
    if (now.linking >= 0 && lv_tick_elaps(link_at) >= LINK_MS) {
        int i = now.linking;
        now.linking = -1;
        if (i == 1 && !refused) { refused = true; trouble(SPEAKER_FAILED, i); return; }
        device[i].known = true;
        now.on = i;
        on_at = lv_tick_get();
        version++;
        resume();
    }
    if (losing && now.on >= 0 && lv_tick_elaps(on_at) >= LOST_MS) {
        losing = false;
        held = home_data.music.on && !home_data.music.paused;
        if (held) music_command(MUSIC_PAUSE, 0);
        trouble(SPEAKER_LOST, now.on);
        now.on = -1;
    }
}

void speakers_find(void)
{
    if (!now.ready) return;
    now.finding = true;
    now.count = 0;
    now.linking = -1;
    find_at = lv_tick_get();
    version++;
}

void speakers_link(int i)
{
    now.finding = false;
    now.trouble = SPEAKER_FINE;
    now.count = LV_MAX(now.count, i + 1);
    now.linking = i;
    link_at = lv_tick_get();
    version++;
}

void speakers_cancel(void)
{
    if (!now.finding && now.linking < 0) return;
    now.finding = false;
    now.linking = -1;
    version++;
}

void speakers_leave(bool forget)
{
    if (now.on < 0) return;
    if (forget) device[now.on].known = false;
    now.on = -1;
    version++;
}

void speakers_set_volume(int pct) { now.volume = LV_CLAMP(0, pct, 100); }

void speakers_clear_trouble(bool go_on)
{
    now.trouble = SPEAKER_FINE;
    version++;
    if (go_on) resume();
}

void speakers_demo(const char *what)
{
    now.ready = true;
    nobody = strstr(what, "loakhong");
    losing = strstr(what, "loamat");
    if (strstr(what, "loa") && !nobody) { now.on = 0; now.count = 1; on_at = lv_tick_get(); }
    lv_timer_create(tick, 50, NULL);
}
