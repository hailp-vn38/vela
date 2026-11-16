#pragma once
#include <string>
#include "audio_codec.h"
class Board {
public:
    static Board& GetInstance() { static Board b; return b; }
    AudioCodec* GetAudioCodec() { static AudioCodec c; return &c; }
    bool GetBatteryLevel(int& level, bool& charging, bool& discharging) { level = battery_level; charging = this->charging; discharging = !this->charging; return true; }
    const char* GetNetworkStateIcon() { return network_icon; }
    int battery_level = 80; bool charging = false;
    const char* network_icon = nullptr;
};
