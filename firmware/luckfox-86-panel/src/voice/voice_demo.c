#include "voice_demo.h"
#include "model.h"

void voice_demo_listen(void)
{
    model_fault(FAULT_NONE, "");
    model_state(VOICE_LISTENING);
}

void voice_demo_ask(const char *text)
{
    model_add(true, text);
    model_state(VOICE_THINKING);
}

void voice_demo_reply(const char *text)
{
    model_add(false, text);
    model_state(VOICE_SPEAKING);
}

void voice_demo_stop(void) { model_state(VOICE_IDLE); }

void voice_demo_read(int at)
{
    model_read(at);
    model_state(at < 0 ? VOICE_IDLE : VOICE_SPEAKING);
}

void voice_demo_fault(voice_fault_t f, const char *text) { model_fault(f, text); }
