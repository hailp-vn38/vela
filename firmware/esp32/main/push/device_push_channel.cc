#include "device_push_channel.h"

#include "board.h"
#include "presence_beat.h"
#include "settings.h"

#include <cJSON.h>
#include <esp_log.h>
#include <esp_random.h>
#include <freertos/FreeRTOS.h>
#include <freertos/event_groups.h>
#include <freertos/task.h>
#include <mqtt.h>

#include <algorithm>
#include <atomic>
#include <charconv>
#include <mutex>
#include <optional>

#define TAG "PUSH"

namespace {
constexpr EventBits_t kStopBit = 1 << 0;
constexpr EventBits_t kDisconnectedBit = 1 << 1;
constexpr EventBits_t kStoppedBit = 1 << 2;
constexpr int kBackoffInitialMs = 5000;
constexpr int kBackoffMaxMs = 300000;
constexpr int kDefaultKeepaliveS = 240;
constexpr int kDefaultPort = 8883;

struct Endpoint {
    std::string host;
    int port = kDefaultPort;
};

// `host:port`; TLS is selected by the MQTT client from port 8883, which is also the default.
Endpoint ParseEndpoint(const std::string& endpoint) {
    Endpoint parsed{endpoint, kDefaultPort};
    auto colon = endpoint.rfind(':');
    if (colon == std::string::npos) {
        return parsed;
    }
    parsed.host = endpoint.substr(0, colon);
    auto port_text = endpoint.substr(colon + 1);
    int port = 0;
    auto [end, error] = std::from_chars(port_text.data(), port_text.data() + port_text.size(), port);
    if (error == std::errc() && end == port_text.data() + port_text.size() && port > 0 &&
        port <= 65535) {
        parsed.port = port;
    } else {
        ESP_LOGW(TAG, "Invalid port in push endpoint, using %d", parsed.port);
    }
    return parsed;
}

std::optional<wake_signal::Fields> ParseSignal(const std::string& payload) {
    cJSON* root = cJSON_ParseWithLength(payload.data(), payload.size());
    if (root == nullptr) {
        return std::nullopt;
    }
    auto number = [root](const char* key) -> std::optional<int64_t> {
        cJSON* item = cJSON_GetObjectItem(root, key);
        if (!cJSON_IsNumber(item)) return std::nullopt;
        return static_cast<int64_t>(item->valuedouble);
    };
    auto text = [root](const char* key) -> std::optional<std::string> {
        cJSON* item = cJSON_GetObjectItem(root, key);
        if (!cJSON_IsString(item)) return std::nullopt;
        return std::string(item->valuestring);
    };
    wake_signal::Fields fields{number("v"), text("type"), text("id"), number("at"),
                               number("expires_at")};
    cJSON_Delete(root);
    return fields;
}
}  // namespace

struct DevicePushChannel::HandledSignal {
    std::mutex mutex;
    std::optional<wake_signal::Identity> identity;
};

struct DevicePushChannel::Run {
    EventGroupHandle_t events = xEventGroupCreate();
    std::atomic<bool> stopping{false};
    std::atomic<StopReason> stop_reason{StopReason::kNone};
    // Set by the task while it has presence credentials, so only then does a voice-session open
    // wait for the `paused` beat; without them the open path never waits.
    std::atomic<bool> presence_configured{false};
    WakeHandler on_wake;
    SessionActiveFn session_active;
    UtcNowFn utc_now_ms;
    std::shared_ptr<HandledSignal> handled;
    ~Run() { vEventGroupDelete(events); }

    void OnMessage(const std::string& payload) {
        auto fields = ParseSignal(payload);
        if (!fields) {
            ESP_LOGW(TAG, "Ignoring unparseable push payload");
            return;
        }
        // An unset clock yields kClockUnset: the signal is ignored, never guessed fresh.
        const int64_t utc_now = utc_now_ms();
        auto verdict = wake_signal::Evaluate(*fields, utc_now, session_active());
        if (verdict != wake_signal::Verdict::kAccept) {
            ESP_LOGI(TAG, "Ignoring wake signal (verdict %d)", static_cast<int>(verdict));
            return;
        }
        wake_signal::Identity identity{*fields->id, *fields->at_ms};
        {
            std::lock_guard<std::mutex> lock(handled->mutex);
            if (handled->identity == identity) {
                ESP_LOGI(TAG, "Ignoring retained copy of handled wake signal");
                return;
            }
        }
        ESP_LOGI(TAG, "Wake signal accepted (id=%s)", identity.id.c_str());
        on_wake(wake_signal::Accepted{identity, *fields->expires_at_ms - utc_now});
    }
};

struct DevicePushChannel::StopWaiterArgs {
    std::shared_ptr<Run> run;
    std::function<void()> on_stopped;
};

DevicePushChannel::DevicePushChannel(WakeHandler on_wake, SessionActiveFn session_active,
                                     UtcNowFn utc_now_ms)
    : on_wake_(std::move(on_wake)),
      session_active_(std::move(session_active)),
      utc_now_ms_(std::move(utc_now_ms)),
      handled_(std::make_shared<HandledSignal>()) {}

DevicePushChannel::~DevicePushChannel() { Stop(); }

bool DevicePushChannel::HasConfig() {
    Settings settings("push", false);
    return !settings.GetString("endpoint").empty() && !settings.GetString("topic").empty();
}

void DevicePushChannel::MarkHandled(const wake_signal::Identity& signal) {
    std::lock_guard<std::mutex> lock(handled_->mutex);
    handled_->identity = signal;
}

void DevicePushChannel::Start() {
    if (run_ != nullptr) {
        return;
    }
    if (!HasConfig()) {
        return;
    }
    auto run = std::make_shared<Run>();
    run->on_wake = on_wake_;
    run->session_active = session_active_;
    run->utc_now_ms = utc_now_ms_;
    run->handled = handled_;
    run_ = run;
    // The task holds its own reference; it outlives Stop() just long enough to disconnect.
    auto* task_ref = new std::shared_ptr<Run>(run);
    if (xTaskCreate(&DevicePushChannel::TaskMain, "push_chan", 6144, task_ref, 3, nullptr) !=
        pdPASS) {
        ESP_LOGE(TAG, "Failed to create push channel task");
        delete task_ref;
        run_.reset();
    }
}

void DevicePushChannel::Stop() {
    Stop(StopReason::kOther);
}

void DevicePushChannel::StopForVoiceSession(std::function<void()> on_stopped) {
    if (run_ == nullptr) {
        if (on_stopped) on_stopped();
        return;
    }

    auto run = run_;
    StopReason expected = StopReason::kNone;
    run->stop_reason.compare_exchange_strong(expected, StopReason::kOpeningVoiceSession);
    run->stopping = true;
    xEventGroupSetBits(run->events, kStopBit);

    if (!run->presence_configured.load()) {
        // No `paused` beat to publish: stop in the background and never delay the session.
        run_.reset();
        if (on_stopped) on_stopped();
        return;
    }

    auto* waiter = new StopWaiterArgs{run, std::move(on_stopped)};
    if (xTaskCreate(&DevicePushChannel::StopWaiter, "push_stop_wait", 3072, waiter, 3,
                    nullptr) != pdPASS) {
        ESP_LOGW(TAG, "Could not create voice-session stop waiter; continuing session open");
        if (waiter->on_stopped) waiter->on_stopped();
        delete waiter;
    }
    run_.reset();
}

void DevicePushChannel::Stop(StopReason reason) {
    if (run_ == nullptr) {
        return;
    }
    auto run = run_;
    StopReason expected = StopReason::kNone;
    run->stop_reason.compare_exchange_strong(expected, reason);
    run->stopping = true;
    xEventGroupSetBits(run->events, kStopBit);
    run_.reset();  // task finishes on its own and frees its Run
}

void DevicePushChannel::StopWaiter(void* arg) {
    auto* waiter = static_cast<StopWaiterArgs*>(arg);
    auto bits = xEventGroupWaitBits(waiter->run->events, kStoppedBit, pdFALSE, pdFALSE,
                                    pdMS_TO_TICKS(presence_beat::kPausedTimeoutMs));
    if ((bits & kStoppedBit) == 0) {
        ESP_LOGW(TAG, "Presence pause/disconnect exceeded %d ms; continuing session open",
                 presence_beat::kPausedTimeoutMs);
    }
    if (waiter->on_stopped) waiter->on_stopped();
    delete waiter;
    vTaskDelete(nullptr);
}

void DevicePushChannel::TaskMain(void* arg) {
    auto holder = std::unique_ptr<std::shared_ptr<Run>>(static_cast<std::shared_ptr<Run>*>(arg));
    std::shared_ptr<Run> run = *holder;
    holder.reset();

    int backoff_ms = kBackoffInitialMs;
    while (!run->stopping) {
        Settings settings("push", false);
        auto endpoint = ParseEndpoint(settings.GetString("endpoint"));
        auto client_id = settings.GetString("client_id");
        auto username = settings.GetString("username");
        auto password = settings.GetString("password");
        auto topic = settings.GetString("topic");
        int keepalive = settings.GetInt("keepalive", kDefaultKeepaliveS);
        auto presence_topic = settings.GetString("presence_topic");
        int presence_interval_seconds = settings.GetInt("p_interval");
        const bool presence_configured =
            presence_beat::Configured(presence_topic, presence_interval_seconds);

        bool connected = false;
        auto network = Board::GetInstance().GetNetwork();
        std::unique_ptr<Mqtt> mqtt = network ? network->CreateMqtt(2) : nullptr;
        run->presence_configured = presence_configured;
        // Decides whether `event` produces a beat and publishes it; false only when a beat was
        // due and the publish failed.
        auto publish_presence = [&](presence_beat::Event event) {
            auto decision = presence_beat::Decide(presence_configured, event);
            return decision.message == presence_beat::Message::kNone ||
                   mqtt->Publish(presence_topic,
                                 std::string(presence_beat::Payload(decision.message)),
                                 decision.qos);
        };
        auto publish_paused = [&]() {
            if (run->stop_reason.load() != StopReason::kOpeningVoiceSession) {
                return;
            }
            if (!publish_presence(presence_beat::Event::kOpenVoiceSession)) {
                ESP_LOGW(TAG, "Presence paused publish failed; closing push channel");
            }
        };
        if (mqtt != nullptr && !endpoint.host.empty() && !topic.empty()) {
            mqtt->SetKeepAlive(keepalive);
            auto* self = run.get();
            mqtt->OnDisconnected([self]() { xEventGroupSetBits(self->events, kDisconnectedBit); });
            mqtt->OnMessage([self, topic](const std::string& message_topic,
                                          const std::string& payload) {
                if (message_topic == topic && !self->stopping) {
                    self->OnMessage(payload);
                }
            });

            ESP_LOGI(TAG, "Connecting to push endpoint %s:%d", endpoint.host.c_str(),
                     endpoint.port);
            xEventGroupClearBits(run->events, kDisconnectedBit);
            if (auto result =
                    mqtt->Connect(endpoint.host, endpoint.port, client_id, username, password);
                result) {
                if (run->stopping) {
                    publish_paused();
                } else if (mqtt->Subscribe(topic, 1)) {
                    connected = true;
                    backoff_ms = kBackoffInitialMs;
                    ESP_LOGI(TAG, "Push channel connected, subscribed to %s", topic.c_str());
                    if (!publish_presence(presence_beat::Event::kSubscribed)) {
                        ESP_LOGW(TAG, "Initial presence beat publish failed");
                    }
                } else if (run->stopping) {
                    publish_paused();
                } else {
                    ESP_LOGW(TAG, "Push subscribe failed");
                }
            } else {
                ESP_LOGW(TAG, "Push connect failed: %s", result.error().ToString().c_str());
            }
        }

        if (connected) {
            TickType_t wait_ticks = portMAX_DELAY;
            if (presence_configured) {
                uint64_t interval_ticks = static_cast<uint64_t>(presence_interval_seconds) *
                                          static_cast<uint64_t>(configTICK_RATE_HZ);
                interval_ticks = std::max<uint64_t>(interval_ticks, 1);
                interval_ticks = std::min<uint64_t>(interval_ticks, portMAX_DELAY - 1);
                wait_ticks = static_cast<TickType_t>(interval_ticks);
            }
            while (true) {
                auto bits = xEventGroupWaitBits(run->events, kStopBit | kDisconnectedBit, pdFALSE,
                                                pdFALSE, wait_ticks);
                if ((bits & kStopBit) != 0) {
                    publish_paused();
                    break;
                }
                if ((bits & kDisconnectedBit) != 0) {
                    break;
                }
                if (!presence_configured) {
                    // Without the OTA sub-block, retain the old signal-only wait behavior.
                    continue;
                }
                if (!publish_presence(presence_beat::Event::kIntervalElapsed)) {
                    // A missed beat must not tear down an otherwise live signal subscription.
                    ESP_LOGW(TAG, "Periodic presence beat publish failed");
                }
            }
        }
        mqtt.reset();  // disconnects and releases the TLS session
        if (run->stopping) {
            break;
        }
        // Exponential backoff with jitter; Stop() interrupts the wait.
        int wait_ms = backoff_ms + static_cast<int>(esp_random() % (backoff_ms / 2 + 1));
        ESP_LOGI(TAG, "Push channel retry in %d ms", wait_ms);
        xEventGroupWaitBits(run->events, kStopBit, pdFALSE, pdFALSE, pdMS_TO_TICKS(wait_ms));
        backoff_ms = std::min(backoff_ms * 2, kBackoffMaxMs);
    }
    ESP_LOGI(TAG, "Push channel stopped");
    xEventGroupSetBits(run->events, kStoppedBit);
    run.reset();
    vTaskDelete(nullptr);
}
