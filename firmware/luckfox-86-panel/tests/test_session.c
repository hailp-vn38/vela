/* Chạy luồng phiên thật với server giả (mock_server.py) và thiết bị âm thanh giả */
#include "pcm.h"
#include "player.h"
#include "speaker.h"
#include "storage.h"
#include "voice.h"
#include "wake_word.h"
#include <math.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static atomic_int chimes, chime_peak, samples_out, out_open, mic_open, mic_broken, both_open;
static atomic_int say_wake, loud = -1;            /* loud: số khung còn có tiếng, sau đó im lặng; -1 = luôn có tiếng */

/* I2S của bo dùng chung xung nhịp: micro 16 kHz và loa 24 kHz không được mở cùng lúc */
bool pcm_out_open(int rate) { (void)rate; if (mic_open) both_open = 1; out_open++; return true; }
bool pcm_out_write(const int16_t *s, int n) { (void)s; samples_out += n; usleep(10000); return true; }
void pcm_out_close(void) { out_open--; }
/* player_hold() gọi hàm này đúng lúc phiên đã bắt đầu mà trạng thái còn là rảnh: nhờ đọc xen vào đó */
static atomic_int speak_in_gap;                   /* 1: xen vào; rồi 2: được nhận, 3: bị từ chối */
void pcm_out_abort(void)
{
    int want = 1;
    if (atomic_compare_exchange_strong(&speak_in_gap, &want, 0)) speak_in_gap = voice_speak("lời xen") ? 2 : 3;
}
void pcm_chime(const int16_t *s, int n)
{
    int peak = 0;
    for (int i = 0; i < n; i++) if (abs(s[i]) > peak) peak = abs(s[i]);
    chime_peak = peak;
    chimes++;
}
bool pcm_in_open(void) { if (out_open) both_open = 1; mic_open++; return !mic_broken; }
void pcm_in_close(void) { mic_open--; }
bool pcm_in_read(int16_t *s, int n)
{
    static int t;
    for (int i = 0; i < n; i++) s[i] = loud ? (int16_t)(8000 * sin(t++ * 0.17)) : 0;
    if (loud > 0) loud--;
    usleep(10000);
    return true;
}

/* Bộ phát hiện giả; model thật kiểm ở test_wake_word.c. say_wake = 1: sau từ đánh thức nói 20 khung rồi im; 2: im luôn */
bool wake_word_init(void) { return true; }
void wake_word_reset(void) {}
bool wake_word_feed(const int16_t *s, int n)
{
    (void)s; (void)n;
    int say = atomic_exchange(&say_wake, 0);
    if (!say) return false;
    loud = say == 1 ? 20 : 0;
    return true;
}

static void check(int ok, const char *what)
{
    char notice[256];
    voice_state_t s = voice_get(notice, sizeof(notice));
    if (ok) return;
    printf("FAIL: %s (state %d, notice \"%s\")\n", what, s, notice);
    exit(1);
}

static void reach(voice_state_t want, const char *what)
{
    for (int i = 0; i < 1000; i++) { if (voice_get(NULL, 0) == want) return; usleep(5000); }
    check(0, what);
}

static void expect_notice(voice_fault_t kind, const char *part)
{
    static uint32_t last;
    uint32_t id;
    char n[256] = "";
    for (int i = 0; i < 1000 && !strstr(n, part); i++) { usleep(5000); voice_get(n, sizeof(n)); }
    check(strstr(n, part) != NULL, part);
    check(voice_fault(&id) == kind && id == last + 1, "loại lỗi");
    last = id;
    reach(VOICE_IDLE, "về trạng thái rảnh sau lỗi");
}

static void expect_link(voice_link_t want, const char *part)
{
    char t[256] = "";
    for (int i = 0; i < 2000; i++) { if (voice_link(t, sizeof(t)) == want && strstr(t, part)) return; usleep(5000); }
    printf("FAIL: chờ link %d \"%s\", đang là %d \"%s\"\n", want, part, voice_link(NULL, 0), t);
    exit(1);
}

static void hear_music(const char *what)
{
    int from = samples_out;
    for (int i = 0; i < 600 && samples_out < from + MUSIC_RATE / 10; i++) usleep(5000);
    check(samples_out >= from + MUSIC_RATE / 10 && voice_get(NULL, 0) == VOICE_IDLE, what);
}

/* Nhạc (fake_music_player.py) nhường loa cho phiên thoại */
static void music(void)
{
    track_t t = { .id = "mua", .title = "mua" };
    voice_set_wake(true);
    for (int i = 0; i < 200 && !mic_open; i++) usleep(5000);
    player_play(&t);
    hear_music("phát nhạc khi đang chờ từ đánh thức");
    check(!mic_open, "phát nhạc thì đóng micro");
    voice_tap();
    reach(VOICE_LISTENING, "chạm để nói khi đang có nhạc");
    check(!out_open, "nghe thì nhạc im");
    reach(VOICE_SPEAKING, "trả lời khi có nhạc đang chờ");
    player_play_query("nang");
    reach(VOICE_IDLE, "nhờ mở nhạc thì đọc xong là hết phiên");
    hear_music("hết phiên thì phát bài vừa nhờ");
    player_t p;
    player_get(&p);
    check(!strcmp(p.track.title, "Bài nang"), "đúng bài vừa nhờ");
    voice_tap();
    reach(VOICE_LISTENING, "gọi lần nữa");
    voice_tap();
    hear_music("kết thúc phiên thì nhạc phát tiếp");
    speak_in_gap = 1;
    voice_tap();
    for (int i = 0; i < 400 && speak_in_gap < 2; i++) usleep(5000);
    check(speak_in_gap == 3, "phiên vừa bắt đầu thì không nhận lời đọc, kẻo nó nằm lại tới phiên sau");
    reach(VOICE_LISTENING, "phiên bị xen vẫn mở bình thường");
    voice_tap();
    hear_music("hết phiên bị xen thì nhạc phát tiếp");
    player_stop();
    for (int i = 0; i < 200 && !mic_open; i++) usleep(5000);
    check(mic_open == 1, "tắt nhạc thì lại chờ từ đánh thức");
    voice_set_wake(false);
    for (int i = 0; i < 200 && mic_open; i++) usleep(5000);
    check(!both_open, "micro và loa không mở cùng lúc khi có nhạc");
}

static void reach_read(int want, const char *what)
{
    for (int i = 0; i < 1000; i++) { if (voice_reading() == want) return; usleep(5000); }
    check(0, what);
}

/* Đọc liền nhiều đoạn; mock báo VIOLATION nếu hai lời cách nhau dưới một giây */
static void reading(void)
{
    static char text[3][SPEAK_MAX] = { "Tin một.", "Tin hai dài.", "Tin ba." };
    static voice_line_t lines[VOICE_LOG];
    int before = chimes;
    setenv("VELA_DEVICE_ID", "read", 1);
    voice_read_skip();
    voice_read_stop();
    usleep(50000);
    check(voice_get(NULL, 0) == VOICE_IDLE, "không đọc thì bỏ qua, dừng không làm gì");
    check(voice_read(text, 3) && voice_reading() == 0, "bắt đầu đọc");
    check(!voice_read(text, 3), "đang đọc thì không nhận thêm");
    reach_read(1, "hết đoạn đầu thì sang đoạn hai");
    reach(VOICE_SPEAKING, "đọc đoạn hai");
    check(!mic_open, "giữa hai đoạn không mở micro");
    voice_read_skip();
    reach_read(2, "bỏ qua thì sang đoạn ba");
    reach_read(-1, "hết đoạn cuối thì xong");
    reach(VOICE_IDLE, "đọc xong thì đóng phiên, không nghe tiếp");
    int n = voice_lines(lines);
    check(n && !strcmp(lines[n - 1].text, "Tin ba."), "đọc đúng đoạn cuối");

    check(voice_read(text + 1, 2), "đọc lần nữa");
    reach(VOICE_THINKING, "chờ server đọc");
    voice_read_skip();
    reach_read(1, "bỏ qua lúc chưa đọc: ngắt ngay khi server bắt đầu");
    voice_read_stop();
    reach(VOICE_IDLE, "dừng đọc");
    check(voice_reading() == -1 && chimes == before && !mic_open && !out_open, "dừng thì loa và micro đều đóng");
    usleep(50000);
    check(voice_get(NULL, 0) == VOICE_IDLE, "dừng rồi không tự mở phiên mới");
    unsetenv("VELA_DEVICE_ID");
}

int main(void)
{
    static voice_line_t lines[VOICE_LOG];
    store_set_int("wake_word", 0);
    voice_set_tools(strdup("[{\"name\":\"self.test\",\"inputSchema\":{\"type\":\"object\"}}]"));
    voice_start();

    int16_t loudness = 10000;
    speaker_rise(60000);
    speaker_scale(&loudness, 1);
    check(loudness >= 200 && loudness < 400, "báo thức bắt đầu rất nhỏ");
    speaker_rise(0);
    loudness = 10000;
    speaker_scale(&loudness, 1);
    check(loudness == 6000, "hết báo thức thì về âm lượng đã chọn");

    voice_tap();
    reach(VOICE_LISTENING, "nghe sau khi nối");
    reach(VOICE_SPEAKING, "đọc lượt 1");
    reach(VOICE_LISTENING, "tự nghe lại khi loa phát xong");
    check(chimes == 1 && chime_peak > 9700 && chime_peak < 9900, "kêu ting một lần, to theo âm lượng 60%");
    check(samples_out == 12 * SPK_FRAME, "loa phát đủ 12 gói");
    check(voice_lines(lines) == 2 && !strcmp(lines[0].text, "Câu hỏi 1") && !strcmp(lines[1].text, "Trả lời 1."), "nội dung hội thoại");

    reach(VOICE_SPEAKING, "đọc lượt 2");
    for (int i = 0; i < 200 && (voice_lines(lines) < 4 || !lines[3].text[0]); i++) usleep(1000);
    check(voice_lines(lines) == 4 && !strcmp(lines[3].text, "Trả lời 2."), "nội dung đọc thẳng");
    voice_tap();
    reach(VOICE_LISTENING, "nghe lại sau khi ngắt lời");
    voice_tap();
    reach(VOICE_IDLE, "kết thúc phiên");
    usleep(50000);
    check(chimes == 1, "các lượt sau trong phiên không kêu nữa");
    check(mic_open == 0, "micro đã đóng");
    check(!both_open, "loa chỉ mở sau khi micro đã đóng");

    /* Đánh thức: mock giữ "slow" 0,4 giây lúc kết nối và báo VIOLATION nếu mất tiếng nói trong lúc đó */
    setenv("VELA_DEVICE_ID", "slow", 1);
    voice_set_wake(true);
    for (int i = 0; i < 200 && !mic_open; i++) usleep(5000);
    check(mic_open == 1 && voice_get(NULL, 0) == VOICE_IDLE, "rảnh mà vẫn nghe từ đánh thức");
    say_wake = 1;
    reach(VOICE_SPEAKING, "trả lời câu nói liền sau từ đánh thức");
    check(chimes == 1, "nói liền sau từ đánh thức thì không kêu đè lên");
    voice_tap();
    reach(VOICE_LISTENING, "nghe tiếp");
    loud = -1;
    voice_tap();
    reach(VOICE_IDLE, "kết thúc phiên được đánh thức");

    setenv("VELA_DEVICE_ID", "mute", 1);
    usleep(100000);
    say_wake = 2;
    reach(VOICE_LISTENING, "đánh thức nhầm");
    usleep(50000);
    check(chimes == 2, "đánh thức rồi im thì có tiếng ting");
    reach(VOICE_IDLE, "đánh thức nhầm thì tự kết thúc sớm");
    voice_set_wake(false);
    for (int i = 0; i < 200 && mic_open; i++) usleep(5000);
    check(!mic_open, "tắt đánh thức thì đóng micro");
    check(!both_open, "micro và loa không mở cùng lúc khi có đánh thức");
    unsetenv("VELA_DEVICE_ID");

    setenv("VELA_DEVICE_ID", "tools", 1);
    voice_tap();
    voice_tool_t call = { 0 };
    for (int i = 0; i < 1000 && !voice_tool_next(&call); i++) usleep(5000);
    check(!strcmp(call.name, "self.test") && call.args && !strcmp(call.args, "{\"n\":5}"), "nhận lệnh gọi tool");
    free(call.args);
    voice_tool_done(&call, "Đã xong \"5\".", false);
    int n = 0;
    for (int i = 0; i < 1000 && (!n || strcmp(lines[n - 1].text, "tool ok")); i++) { usleep(5000); n = voice_lines(lines); }
    check(n && !strcmp(lines[n - 1].text, "tool ok"), "server nhận đúng kết quả tool");
    voice_tap();
    reach(VOICE_IDLE, "kết thúc phiên có tool");
    unsetenv("VELA_DEVICE_ID");

    music();

    setenv("VELA_DEVICE_ID", "mute", 1);
    int before = chimes, played = samples_out;
    check(voice_speak("Chào \"An\"!"), "rảnh thì nhận lời đọc");
    reach(VOICE_SPEAKING, "đọc lời panel gửi");
    reach(VOICE_LISTENING, "đọc xong thì nghe tiếp");
    check(!voice_speak("lời cũ"), "đang có phiên thì không nhận lời đọc");
    usleep(50000);
    check(voice_get(NULL, 0) == VOICE_LISTENING, "từ chối lời đọc thì phiên vẫn chạy");
    n = voice_lines(lines);
    check(n && !lines[n - 1].from_user && !strcmp(lines[n - 1].text, "Chào \"An\"!"), "phụ đề là lời panel gửi");
    check(samples_out - played == 30 * SPK_FRAME / 3, "loa phát đủ lời");
    reach(VOICE_IDLE, "không ai nói thì tự kết thúc sớm");
    check(chimes == before, "đọc bản tin thì không kêu ting");
    voice_tap();
    reach(VOICE_LISTENING, "gọi lại thì nghe ngay, không đọc lời đã bị từ chối");
    voice_tap();
    reach(VOICE_IDLE, "kết thúc phiên gọi lại");
    setenv("VELA_DEVICE_ID", "noread", 1);         /* không đọc được thì im: expect_notice bên dưới kiểm không có lỗi nào chen vào */
    voice_speak("x");
    reach(VOICE_THINKING, "chờ server đọc");
    reach(VOICE_IDLE, "server không đọc thì thôi");
    setenv("VELA_DEVICE_ID", "denied", 1);
    voice_speak("x");
    usleep(300000);
    reach(VOICE_IDLE, "không nối được thì thôi");
    unsetenv("VELA_DEVICE_ID");

    reading();
    setenv("VELA_DEVICE_ID", "noread", 1);
    static char one[1][SPEAK_MAX] = { "x" };
    voice_read(one, 1); expect_notice(FAULT_REFUSED, "không đọc được tin");
    unsetenv("VELA_DEVICE_ID");

    mic_broken = 1;
    voice_tap(); expect_notice(FAULT_MIC, "micro");
    setenv("VELA_DEVICE_ID", "denied", 1);
    voice_tap(); expect_notice(FAULT_DENIED, "chưa cho phép");
    setenv("VELA_DEVICE_ID", "code", 1);
    voice_tap(); expect_link(LINK_CODE, "123456");           /* phiên gặp mã: chuyển sang chờ nhập mã */
    voice_check(false);
    expect_link(LINK_NONE, "");
    setenv("VELA_DEVICE_ID", "claim", 1);                     /* mã qua OTA, lần hỏi sau thì đã được nhận */
    voice_check(true); expect_link(LINK_CODE, "123456"); expect_link(LINK_OK, "");
    setenv("VELA_DEVICE_ID", "wsclaim", 1);                   /* mã qua phiên thoại */
    voice_check(true); expect_link(LINK_CODE, "654321"); expect_link(LINK_OK, "");
    setenv("VELA_DEVICE_ID", "denied", 1);
    voice_check(true); expect_link(LINK_FAIL, "chưa cho phép");
    setenv("VELA_SERVER", "127.0.0.1:1", 1);
    before = chimes;
    voice_tap(); expect_notice(FAULT_NO_SERVER, "Không kết nối được");
    voice_check(true); expect_link(LINK_UNREACHABLE, "Không kết nối được");
    check(chimes == before, "nối hỏng thì không kêu");
    puts("session: ok");
    fflush(stdout);
    _exit(0);                       /* không exit(): luồng nhạc đang chờ đọc giữ khóa của FILE, glibc 2.39 trở lên treo ở đó */
}
