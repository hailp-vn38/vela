#include "lyrics.h"
#include "song_lyrics.h"
#include <stddef.h>

static song_lyrics_t song;

const lyrics_t *song_words(void)
{
    static lyric_t line[SONG_LINES];
    static lyrics_t all[2];                   /* thay nhau, để lời mới là con trỏ mới */
    static unsigned seen, turn;
    if (song_lyrics_get(&song, &seen)) {
        for (int i = 0; i < song.n; i++) line[i] = (lyric_t){ song.line[i].at, song.line[i].text };
        all[++turn % 2] = (lyrics_t){ song.timed, line, song.n };
    }
    return song.n ? &all[turn % 2] : NULL;
}

bool song_words_loading(void) { return song.loading; }
