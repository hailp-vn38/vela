#ifndef PUSH_PRESENCE_BEAT_H
#define PUSH_PRESENCE_BEAT_H

#include <cstdint>
#include <string_view>

namespace presence_beat {

enum class Event { kSubscribed, kIntervalElapsed, kOpenVoiceSession, kOtherStop };
enum class Message { kNone, kBeat, kPaused };

struct Decision {
    Message message = Message::kNone;
    int qos = 0;
};

constexpr int kPausedTimeoutMs = 500;

inline bool Configured(std::string_view topic, int interval_seconds) {
    return !topic.empty() && interval_seconds > 0;
}

inline Decision Decide(bool configured, Event event) {
    if (!configured) {
        return {};
    }
    switch (event) {
        case Event::kSubscribed:
        case Event::kIntervalElapsed:
            return {Message::kBeat, 0};
        case Event::kOpenVoiceSession:
            return {Message::kPaused, 1};
        case Event::kOtherStop:
            return {};
    }
    return {};
}

inline std::string_view Payload(Message message) {
    switch (message) {
        case Message::kBeat:
            return R"({"v":1,"type":"beat"})";
        case Message::kPaused:
            return R"({"v":1,"type":"paused"})";
        case Message::kNone:
            return {};
    }
    return {};
}

}  // namespace presence_beat

#endif  // PUSH_PRESENCE_BEAT_H
