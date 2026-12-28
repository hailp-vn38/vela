/* Tách khỏi player.c để scenery.c dùng mà không kéo theo loa và micro */
#include "player.h"
#include <stdlib.h>

#ifndef MUSIC_PLAYER_BIN
#define MUSIC_PLAYER_BIN "/usr/bin/music-player"
#endif

const char *player_bin(void)
{
    const char *bin = getenv("VELA_MUSIC_PLAYER");
    return bin ? bin : MUSIC_PLAYER_BIN;
}
