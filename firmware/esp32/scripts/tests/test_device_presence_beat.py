import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PUSH = ROOT / "main" / "push"


class PresenceBeatDecisionTest(unittest.TestCase):
    def run_driver(self, body: str):
        source = (
            '#include <cassert>\n#include "presence_beat.h"\nint main() {\n'
            + textwrap.dedent(body)
            + "\n}\n"
        )
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / "t.cc"
            exe = Path(tmp) / "t"
            src.write_text(source)
            subprocess.run(
                ["c++", "-std=c++20", "-I", str(PUSH), str(src), "-o", str(exe)],
                check=True,
            )
            subprocess.run([str(exe)], check=True)

    def test_subscription_and_interval_send_private_qos_zero_beats(self):
        self.run_driver(
            r'''
            using namespace presence_beat;
            auto first = Decide(true, Event::kSubscribed);
            assert(first.message == Message::kBeat && first.qos == 0);
            assert(Payload(first.message) == "{\"v\":1,\"type\":\"beat\"}");
            auto periodic = Decide(true, Event::kIntervalElapsed);
            assert(periodic.message == Message::kBeat && periodic.qos == 0);
            assert(Payload(periodic.message) == "{\"v\":1,\"type\":\"beat\"}");
            '''
        )

    def test_only_voice_session_stop_sends_a_qos_one_paused_message(self):
        self.run_driver(
            r'''
            using namespace presence_beat;
            auto session = Decide(true, Event::kOpenVoiceSession);
            assert(session.message == Message::kPaused && session.qos == 1);
            assert(Payload(session.message) == "{\"v\":1,\"type\":\"paused\"}");
            assert(kPausedTimeoutMs == 500);
            auto other = Decide(true, Event::kOtherStop);
            assert(other.message == Message::kNone && other.qos == 0);
            '''
        )

    def test_missing_or_disabled_presence_grant_never_publishes(self):
        self.run_driver(
            r'''
            using namespace presence_beat;
            assert(!Configured("", 60));
            assert(!Configured("presence/device", 0));
            assert(!Configured("presence/device", -1));
            assert(Configured("presence/device", 15));
            assert(Decide(false, Event::kSubscribed).message == Message::kNone);
            assert(Decide(false, Event::kIntervalElapsed).message == Message::kNone);
            assert(Decide(false, Event::kOpenVoiceSession).message == Message::kNone);
            assert(Decide(false, Event::kOtherStop).message == Message::kNone);
            assert(Payload(Message::kNone).empty());
            '''
        )


if __name__ == "__main__":
    unittest.main()
