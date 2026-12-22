#include "wake_word.h"
#include "frontend.h"
#include "frontend_util.h"
#include "tensorflow/lite/micro/micro_interpreter.h"
#include "tensorflow/lite/micro/micro_mutable_op_resolver.h"
#include "tensorflow/lite/micro/micro_resource_variable.h"
#include "tensorflow/lite/micro/schema/schema_generated.h"
#include <string.h>

extern "C" const unsigned char wake_model_data[];

/* Đi cùng model: lấy từ alexa.json của micro-wake-word-models */
#define CUTOFF 230                            /* 0,9 trên thang 0–255 */
#define WINDOW 5                              /* số xác suất gần nhất lấy trung bình */
#define ARENA_SIZE (48 * 1024)                /* alexa.json ghi 22 KB cho ESP32; con trỏ và kernel ở đây khác */

#define FEATURES 40
#define STEP_MS 10
#define COOLDOWN 100                          /* số bước 10 ms bỏ qua sau khi reset, để model quên tiếng cũ */

static FrontendState frontend;
static tflite::MicroInterpreter *interp;
static int filled, cooldown, pos;
static uint8_t recent[WINDOW];

static bool frontend_init(void)
{
    /* Phải đúng các tham số lúc huấn luyện microWakeWord */
    FrontendConfig c;
    FrontendFillConfigWithDefaults(&c);
    c.window.size_ms = 30;
    c.window.step_size_ms = STEP_MS;
    c.filterbank.num_channels = FEATURES;
    c.filterbank.lower_band_limit = 125.0f;
    c.filterbank.upper_band_limit = 7500.0f;
    c.noise_reduction.smoothing_bits = 10;
    c.noise_reduction.even_smoothing = 0.025f;
    c.noise_reduction.odd_smoothing = 0.06f;
    c.noise_reduction.min_signal_remaining = 0.05f;
    c.pcan_gain_control.enable_pcan = 1;
    c.pcan_gain_control.strength = 0.95f;
    c.pcan_gain_control.offset = 80.0f;
    c.pcan_gain_control.gain_bits = 21;
    c.log_scale.enable_log = 1;
    c.log_scale.scale_shift = 6;
    return FrontendPopulateState(&c, &frontend, 16000);
}

bool wake_word_init(void)
{
    alignas(16) static uint8_t arena[ARENA_SIZE], var_arena[2048];
    static tflite::MicroMutableOpResolver<13> ops;
    ops.AddCallOnce(); ops.AddVarHandle(); ops.AddReadVariable(); ops.AddAssignVariable();
    ops.AddReshape(); ops.AddStridedSlice(); ops.AddConcatenation(); ops.AddSplitV();
    ops.AddConv2D(); ops.AddDepthwiseConv2D(); ops.AddFullyConnected(); ops.AddLogistic(); ops.AddQuantize();
    if (!frontend_init()) return false;
    auto *vars = tflite::MicroResourceVariables::Create(tflite::MicroAllocator::Create(var_arena, sizeof(var_arena)), 20);
    static tflite::MicroInterpreter it(tflite::GetModel(wake_model_data), ops, arena, sizeof(arena), vars);
    if (it.AllocateTensors() != kTfLiteOk) return false;
    interp = &it;
    wake_word_reset();
    return true;
}

void wake_word_reset(void)
{
    memset(recent, 0, sizeof(recent));
    filled = 0;
    cooldown = COOLDOWN;
    FrontendReset(&frontend);
}

/* Thang đo đầu vào của model: đặc trưng 0–666 ứng với int8 -128–127 */
static int8_t quantize(uint16_t v)
{
    int q = (v * 256 + 333) / 666 - 128;
    return (int8_t)(q > 127 ? 127 : q);
}

static bool step(const uint16_t *features)
{
    TfLiteTensor *in = interp->input(0);
    for (int i = 0; i < FEATURES; i++) in->data.int8[filled * FEATURES + i] = quantize(features[i]);
    if (cooldown) cooldown--;
    if (++filled < in->dims->data[1]) return false;
    filled = 0;
    if (interp->Invoke() != kTfLiteOk) return false;
    recent[pos] = interp->output(0)->data.uint8[0];
    pos = (pos + 1) % WINDOW;
    int sum = 0;
    for (int i = 0; i < WINDOW; i++) sum += recent[i];
    return !cooldown && sum > CUTOFF * WINDOW;
}

bool wake_word_feed(const int16_t *pcm, int n)
{
    if (!interp) return false;
    while (n > 0) {
        size_t used;
        FrontendOutput f = FrontendProcessSamples(&frontend, pcm, (size_t)n, &used);
        pcm += used;
        n -= (int)used;
        if (f.size == FEATURES && step(f.values)) return true;
    }
    return false;
}
