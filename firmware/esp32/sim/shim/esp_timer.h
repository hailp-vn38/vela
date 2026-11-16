#pragma once
#include <atomic>
#include <chrono>
#include <cstdint>
#include <memory>
#include <thread>
#include "esp_err.h"
enum esp_timer_dispatch_t { ESP_TIMER_TASK };
struct esp_timer_create_args_t {
    void (*callback)(void*);
    void* arg;
    esp_timer_dispatch_t dispatch_method;
    const char* name;
    bool skip_unhandled_events;
};
struct SimTimer {
    esp_timer_create_args_t args;
    std::shared_ptr<std::atomic<uint64_t>> gen = std::make_shared<std::atomic<uint64_t>>(0);
};
typedef SimTimer* esp_timer_handle_t;
inline esp_err_t esp_timer_create(const esp_timer_create_args_t* a, esp_timer_handle_t* out) {
    auto* t = new SimTimer(); t->args = *a; *out = t; return ESP_OK;
}
inline esp_err_t esp_timer_stop(esp_timer_handle_t t) { if (t) ++*t->gen; return ESP_OK; }
inline esp_err_t esp_timer_delete(esp_timer_handle_t t) { if (t) ++*t->gen; return ESP_OK; }  // leak: thread may still hold args
inline esp_err_t esp_timer_start_once(esp_timer_handle_t t, uint64_t us) {
    uint64_t g = ++*t->gen; auto gen = t->gen; auto cb = t->args.callback; auto arg = t->args.arg;
    std::thread([=] { std::this_thread::sleep_for(std::chrono::microseconds(us)); if (gen->load() == g) cb(arg); }).detach();
    return ESP_OK;
}
inline esp_err_t esp_timer_start_periodic(esp_timer_handle_t t, uint64_t us) {
    uint64_t g = ++*t->gen; auto gen = t->gen; auto cb = t->args.callback; auto arg = t->args.arg;
    std::thread([=] { while (gen->load() == g) { std::this_thread::sleep_for(std::chrono::microseconds(us)); if (gen->load() == g) cb(arg); } }).detach();
    return ESP_OK;
}
inline int64_t esp_timer_get_time() { return std::chrono::duration_cast<std::chrono::microseconds>(std::chrono::steady_clock::now().time_since_epoch()).count(); }
