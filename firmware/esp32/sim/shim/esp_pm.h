#pragma once
#include "esp_err.h"
typedef void* esp_pm_lock_handle_t;
#define ESP_PM_APB_FREQ_MAX 1
inline esp_err_t esp_pm_lock_create(int, int, const char*, esp_pm_lock_handle_t*) { return ESP_ERR_NOT_SUPPORTED; }
inline esp_err_t esp_pm_lock_acquire(esp_pm_lock_handle_t) { return ESP_OK; }
inline esp_err_t esp_pm_lock_release(esp_pm_lock_handle_t) { return ESP_OK; }
inline esp_err_t esp_pm_lock_delete(esp_pm_lock_handle_t) { return ESP_OK; }
