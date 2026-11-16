#pragma once
#include <functional>
#include <string_view>
#include "device_state.h"
class Application {
public:
    static Application& GetInstance() { static Application a; return a; }
    DeviceState GetDeviceState() const { return state; }
    void Schedule(std::function<void()> f) { f(); }
    void PlaySound(const std::string_view&) {}
    DeviceState state = kDeviceStateIdle;
};
