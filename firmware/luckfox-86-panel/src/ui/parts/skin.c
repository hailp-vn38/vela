#include "skin.h"
#include "land.h"

uint32_t skin_pick(uint32_t bay, uint32_t terrace, uint32_t city)
{
    switch (theme_get()) {
    case THEME_TERRACE: return terrace;
    case THEME_CITY: return city;
    default: return bay;
    }
}

uint32_t skin_ink(uint32_t bay) { return skin_pick(bay, land()->ink, 0xffffff); }
uint32_t skin_lit(uint32_t bay) { return skin_pick(bay, land_ink(land(), 1), 0xffffff); }
uint32_t skin_bar(uint32_t bay) { return skin_pick(bay, land()->tier[7], 0x0f1626); }
uint32_t skin_key(uint32_t bay) { return skin_pick(bay, land()->ripe, 0xffd9a0); }
