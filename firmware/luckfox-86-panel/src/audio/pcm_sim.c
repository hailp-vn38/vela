#ifdef APP_SIM
#include "pcm.h"
#include <SDL2/SDL.h>
#include <pthread.h>

static SDL_AudioDeviceID out, in, chime;
static SDL_atomic_t aborted;
static int out_rate;

static SDL_AudioDeviceID open_dev(int capture, int rate)
{
    static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;   /* đầu phiên, micro và tiếng "ting" mở cùng lúc, mà SDL không chịu được */
    SDL_AudioSpec want = { .freq = rate, .format = AUDIO_S16SYS, .channels = 1, .samples = 480 };
    pthread_mutex_lock(&mu);
    SDL_AudioDeviceID d = SDL_InitSubSystem(SDL_INIT_AUDIO) ? 0 : SDL_OpenAudioDevice(NULL, capture, &want, NULL, 0);
    pthread_mutex_unlock(&mu);
    if (d) SDL_PauseAudioDevice(d, 0);
    return d;
}

bool pcm_out_open(int rate) { SDL_AtomicSet(&aborted, 0); return (out = open_dev(0, out_rate = rate)) != 0; }

bool pcm_out_write(const int16_t *s, int n)
{
    while (!SDL_AtomicGet(&aborted) && SDL_GetQueuedAudioSize(out) > (Uint32)out_rate / 10 * 2) SDL_Delay(5);
    return !SDL_AtomicGet(&aborted) && SDL_QueueAudio(out, s, (Uint32)n * 2) == 0;
}

void pcm_out_close(void)
{
    while (!SDL_AtomicGet(&aborted) && SDL_GetQueuedAudioSize(out)) SDL_Delay(5);
    if (out) SDL_CloseAudioDevice(out);
    out = 0;
}

void pcm_chime(const int16_t *s, int n)
{
    if (!chime) chime = open_dev(0, MIC_RATE);               /* máy tính mở nhiều thiết bị cùng lúc được: để mở luôn */
    if (chime) SDL_QueueAudio(chime, s, (Uint32)n * 2);
}

void pcm_out_abort(void) { SDL_AtomicSet(&aborted, 1); }

bool pcm_in_open(void) { return (in = open_dev(1, MIC_RATE)) != 0; }

bool pcm_in_read(int16_t *s, int n)
{
    Uint8 *b = (Uint8 *)s;
    for (Uint32 left = (Uint32)n * 2, idle = 0; left; ) {
        Uint32 r = SDL_DequeueAudio(in, b, left);
        b += r; left -= r;
        if (r) idle = 0;
        else if (++idle > 400) return false;            /* 2 giây không có dữ liệu */
        else SDL_Delay(5);
    }
    return true;
}

void pcm_in_close(void) { if (in) SDL_CloseAudioDevice(in); in = 0; }
#endif
