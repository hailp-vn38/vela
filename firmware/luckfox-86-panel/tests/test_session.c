/* Chạy luồng phiên thật với server giả (mock_server.py) và thiết bị âm thanh giả */
#include "pcm.h"
#include "voice.h"
#include <math.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static atomic_int samples_out, mic_open, mic_broken, both_open;

/* I2S của bo dùng chung xung nhịp: micro 16 kHz và loa 24 kHz không được mở cùng lúc */
bool pcm_out_open(void) { if (mic_open) both_open = 1; return true; }
bool pcm_out_write(const int16_t *s, int n) { (void)s; samples_out += n; usleep(10000); return true; }
void pcm_out_close(void) {}
void pcm_out_abort(void) {}
bool pcm_in_open(void) { mic_open++; return !mic_broken; }
void pcm_in_close(void) { mic_open--; }
bool pcm_in_read(int16_t *s, int n)
{
    static int t;
    for (int i = 0; i < n; i++) s[i] = (int16_t)(8000 * sin(t++ * 0.17));
    usleep(10000);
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

static void expect_notice(const char *part)
{
    char n[256] = "";
    for (int i = 0; i < 1000 && !strstr(n, part); i++) { usleep(5000); voice_get(n, sizeof(n)); }
    check(strstr(n, part) != NULL, part);
    reach(VOICE_IDLE, "về trạng thái rảnh sau lỗi");
}

int main(void)
{
    static voice_line_t lines[VOICE_LOG];
    voice_start();

    voice_tap();
    reach(VOICE_LISTENING, "nghe sau khi nối");
    reach(VOICE_SPEAKING, "đọc lượt 1");
    reach(VOICE_LISTENING, "tự nghe lại khi loa phát xong");
    check(samples_out == 12 * SPK_FRAME, "loa phát đủ 12 gói");
    check(voice_lines(lines) == 2 && !strcmp(lines[0].text, "Câu hỏi 1") && !strcmp(lines[1].text, "Trả lời 1."), "nội dung hội thoại");

    reach(VOICE_SPEAKING, "đọc lượt 2");
    voice_tap();
    reach(VOICE_LISTENING, "nghe lại sau khi ngắt lời");
    voice_tap();
    reach(VOICE_IDLE, "kết thúc phiên");
    usleep(50000);
    check(mic_open == 0, "micro đã đóng");
    check(!both_open, "loa chỉ mở sau khi micro đã đóng");

    mic_broken = 1;
    voice_tap(); expect_notice("micro");
    setenv("VELA_DEVICE_ID", "denied", 1);
    voice_tap(); expect_notice("chưa cho phép");
    setenv("VELA_DEVICE_ID", "code", 1);
    voice_tap(); expect_notice("123456");
    setenv("VELA_SERVER", "127.0.0.1:1", 1);
    voice_tap(); expect_notice("Không kết nối được");
    puts("session: ok");
    return 0;
}
