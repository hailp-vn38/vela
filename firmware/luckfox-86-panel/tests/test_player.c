/* player.c với music-player giả (fake_music_player.py) và thiết bị âm thanh giả */
#include "song_lyrics.h"
#include "music_catalog.h"
#include "pcm.h"
#include "player.h"
#include "speaker.h"
#include "wake_word.h"
#include <signal.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d: %s (\"%s\", lỗi \"%s\")\n", __FILE__, __LINE__, #c, get().track.title, get().error); exit(1); } } while (0)
#define SOON(c) do { for (int i = 0; i < 300 && !(c); i++) usleep(10000); CHECK(c); } while (0)

static atomic_int opened, written, sample, rate_seen;

bool pcm_out_open(int rate) { rate_seen = rate; opened++; return true; }
bool pcm_out_write(const int16_t *s, int n) { sample = s[0]; written += n; usleep(1000); return true; }
void pcm_out_close(void) { opened--; }
void pcm_out_abort(void) {}
void pcm_chime(const int16_t *s, int n) { (void)s; (void)n; }
bool pcm_in_open(void) { return false; }
void pcm_in_close(void) {}
bool pcm_in_read(int16_t *s, int n) { (void)s; (void)n; return false; }
bool wake_word_init(void) { return false; }
void wake_word_reset(void) {}
bool wake_word_feed(const int16_t *s, int n) { (void)s; (void)n; return false; }

static player_t get(void) { player_t p; player_get(&p); return p; }
static bool title(const char *t) { return !strcmp(get().track.title, t); }
static track_t song(const char *id) { track_t t = { .seconds = 9 }; strcpy(t.id, id); strcpy(t.title, id); return t; }
static bool sounds(void) { int was = written; usleep(100000); return written > was; }

static void searching(void)
{
    track_t found[PLAYER_FOUND];
    player_search(FIND_PANEL, "mua");
    SOON(player_found(FIND_PANEL, found) == 2);
    CHECK(!strcmp(found[0].title, "Bài mua") && found[0].seconds == 200);
    player_search(FIND_PANEL, "khong co");
    SOON(player_found(FIND_PANEL, found) == 0);
    player_search(FIND_PANEL, "mat mang");
    SOON(player_found(FIND_PANEL, found) == -2);
    player_search(FIND_WEB, "mua");           /* web tìm thì kết quả của panel còn nguyên */
    SOON(player_found(FIND_WEB, found) == 2);
    CHECK(player_found(FIND_PANEL, found) == -2);
    CHECK(!get().on && !opened);
}

static void covers(void)
{
    static uint32_t pic[PLAYER_COVER * PLAYER_COVER];
    unsigned seen = 0;
    track_t t = song("mua"), bare = song("nang");
    player_play(&t);
    bool got = false;
    SOON(got || (got = player_cover(pic, &seen)));
    CHECK(pic[0] == 0xff000003 && pic[PLAYER_COVER * PLAYER_COVER - 1] == 0xff000003);
    CHECK(!player_cover(pic, &seen));
    player_play(&bare);                       /* bài không có bìa: không lấy nhầm bìa bài trước */
    SOON(title("nang") && sounds());
    seen = 0;
    CHECK(!player_cover(pic, &seen));
    player_stop();
    SOON(!opened);
}

static void controls(void)
{
    player_play_query("mua");
    CHECK(get().on && title("mua"));
    SOON(title("Bài mua") && opened);
    SOON(sounds());
    CHECK(rate_seen == MUSIC_RATE && sample == 500);         /* âm lượng 50% */
    CHECK(player_busy());
    player_pause(true);
    SOON(!opened);
    CHECK(!player_busy() && !sounds());
    player_seek(90);
    SOON(get().at == 90);
    player_pause(false);
    SOON(sounds());
    player_skip(1);                           /* radio trả lại cả bài đang phát: không được lặp */
    SOON(title("Bài tiep1") && sounds());
    player_skip(-1);
    SOON(title("Bài mua"));
    player_stop();
    SOON(!opened);
    CHECK(!get().on);
}

static void holding(void)
{
    track_t t = song("mua");
    player_play(&t);
    SOON(sounds());
    player_hold(HOLD_VOICE, true);
    CHECK(!opened && !player_busy() && player_waiting() && !player_requested());
    player_hold(HOLD_ALERT, true);
    player_hold(HOLD_VOICE, false);
    CHECK(!sounds());
    player_hold(HOLD_ALERT, false);
    SOON(sounds());
    player_hold(HOLD_VOICE, true);
    player_play_query("nang");                /* nhờ mở nhạc ngay trong phiên thoại */
    SOON(title("Bài nang"));
    CHECK(player_requested() && !opened);
    player_pause(true);
    CHECK(!player_requested());
    player_hold(HOLD_VOICE, false);
    CHECK(!sounds());
    player_stop();
}

static void queue(void)
{
    track_t t = song("ngan");
    player_play(&t);
    SOON(!strncmp(get().track.id, "tiep", 4) && sounds());   /* hết bài thì sang bài hợp với nó */
    player_repeat(true);
    t = song("ngan");
    player_play(&t);
    usleep(600000);
    CHECK(title("ngan") && player_busy());
    player_repeat(false);
    t = song("cuoi");
    player_play(&t);
    SOON(!get().on && !opened);               /* không còn bài nào */
}

static void lists(void)
{
    static catalog_t c;
    static track_t page[CATALOG_TRACKS];
    unsigned seen = 0;
    CHECK(!catalog_get(&c, &seen));
    setenv("VELA_FAKE_OFFLINE", "1", 1);      /* tiến trình con đang chạy không thấy biến này */
    catalog_load();
    SOON(catalog_state() == CATALOG_READY);
    CHECK(catalog_get(&c, &seen) && !catalog_get(&c, &seen));
    CHECK(c.picks_n == 2 && c.chart_n == 1 && c.lists_n == 1 && c.artists_n == 1);
    CHECK(!strcmp(c.lists[0].id, "l1") && !strcmp(c.lists[0].kind, "playlist") && c.lists[0].color == 0x123456 && !c.lists[0].art[0]);
    CHECK(!strcmp(c.chart_track[0].title, "Bài c1"));
    catalog_open("artist", "a1");
    SOON(catalog_page(page) == 3);
    CHECK(!strcmp(page[0].id, "artist1"));
    player_play_list(page, 3, 1);
    SOON(title("Bài b2") && sounds());
    player_skip(1);
    SOON(title("Bài b3"));
    player_skip(-1);
    player_skip(-1);
    SOON(title("Bài artist1"));
    player_shuffle(true);                     /* bắt đầu từ bài giữa thì hai bài kia vẫn tới lượt */
    player_play_list(page, 3, 1);
    CHECK(title("Bài b2"));
    player_skip(1);
    player_skip(1);
    CHECK(title("Bài b3") || title("Bài artist1"));
    player_shuffle(false);
    catalog_open("playlist", "matmang");
    SOON(catalog_page(page) == -2);
    track_t t = song("chet");
    player_play(&t);
    SOON(get().error[0]);                     /* tiến trình con mới sẽ thấy VELA_FAKE_OFFLINE */
    catalog_load();
    SOON(catalog_state() == CATALOG_FAILED);
    CHECK(!catalog_get(&c, &seen));
    unsetenv("VELA_FAKE_OFFLINE");
    player_stop();
}

static void words(void)
{
    static song_lyrics_t l;
    unsigned seen = 0;
    track_t t = song("mua"), none = song("nang"), plain = song("thuan"), lost = song("hoiloi");
    player_play(&t);
    SOON((song_lyrics_get(&l, &seen), l.n));
    CHECK(!l.loading && l.timed && l.n == 3 && !strcmp(l.id, "mua") && !song_lyrics_get(&l, &seen));
    CHECK(!l.line[0].text[0] && !strcmp(l.line[1].text, "mua") && !strcmp(l.line[2].text, " 200"));      /* độ dài thật, không phải 9 */

    SOON(sounds());
    player_seek_ms(14350);
    CHECK(get().at == 14 && player_ms() >= 14350 && player_ms() < 14600);
    int from = player_ms();
    usleep(200000);
    int gone = player_ms() - from;
    CHECK(gone >= 190 && gone < 500);
    player_pause(true);
    from = player_ms();
    usleep(100000);
    CHECK(player_ms() == from);
    player_pause(false);
    SOON(sounds());
    usleep(2000000);                          /* music-player giả không báo vị trí nữa: như đang chờ mạng */
    CHECK(player_ms() - from <= 1700);
    player_hold(HOLD_ALERT, true);
    from = player_ms();
    usleep(100000);
    CHECK(player_ms() == from);
    player_hold(HOLD_ALERT, false);

    player_play(&none);
    SOON((song_lyrics_get(&l, &seen), !strcmp(l.id, "nang")));       /* đổi bài là bỏ ngay lời bài cũ */
    CHECK(!l.n);
    player_play(&plain);
    SOON((song_lyrics_get(&l, &seen), l.n));
    CHECK(!l.timed && l.n == 1);
    player_play(&lost);
    SOON((song_lyrics_get(&l, &seen), !strcmp(l.id, "hoiloi")));
    SOON((song_lyrics_get(&l, &seen), !l.loading));
    CHECK(!l.n);
    lost = song("matmang");
    player_play(&lost);                       /* không phát được thì cũng thôi báo đang tìm lời */
    SOON((song_lyrics_get(&l, &seen), !strcmp(l.id, "matmang") && !l.loading));
    player_stop();
}

static void failures(void)
{
    track_t t = song("hong");
    player_play(&t);
    SOON(!strncmp(get().track.id, "tiep", 4) || get().error[0]);
    t = song("dut");
    player_play(&t);
    SOON(title("dut") && sounds());           /* đứt một lần thì tự mở lại */
    t = song("matmang");
    player_play(&t);
    SOON(!strcmp(get().error, "Mất mạng, chưa phát được"));
    t = song("chan");
    player_play(&t);
    SOON(!strncmp(get().error, "YouTube đang từ chối", 10));
    player_play_query("khong co");
    SOON(!strcmp(get().error, "Không tìm thấy bài này"));
    CHECK(get().on && get().paused);
    player_play_query("mat mang");
    SOON(!strcmp(get().error, "Chưa tìm được, kiểm tra Wi-Fi"));
    t = song("chet");
    player_play(&t);
    SOON(!strcmp(get().error, "Trình phát nhạc vừa dừng"));
    t = song("mua");
    player_play(&t);                          /* tự chạy lại tiến trình */
    SOON(sounds());
    CHECK(!get().error[0]);
    player_stop();
}

int main(void)
{
    signal(SIGPIPE, SIG_IGN);
    speaker_set_volume(50, false);
    player_start(NULL);
    searching();
    controls();
    covers();
    holding();
    queue();
    lists();
    words();
    failures();
    puts("player: ok");
    fflush(stdout);
    _exit(0);                       /* không exit(): luồng nhạc đang chờ đọc giữ khóa của FILE, glibc 2.39 trở lên treo ở đó */
}
