# Thành phần của bên thứ ba

| Thành phần | Nằm ở | Giấy phép |
| --- | --- | --- |
| [luckfox-86-panel-ui](https://github.com/vienkmt/luckfox-86-panel-ui) v1.1 | `src/platform/` (trừ `hal*`), `src/net/ws.c`, `src/ui/wifi_screen.c`, `src/ui/keyboard.c`, `lv_conf.h`, `docker/`, `scripts/install.sh`, `scripts/S99lvgl*`, `tools/raw2png.py`, một phần nội dung `docs/` | MIT, `third_party/luckfox-86-panel-ui.LICENSE` |
| [LVGL](https://github.com/lvgl/lvgl) 9.2 | tải bằng `scripts/fetch-deps.sh` | MIT |
| [Opus](https://opus-codec.org) 1.5.2 | tải bằng `scripts/fetch-deps.sh` | BSD 3-Clause |
| [TensorFlow Lite Micro](https://github.com/espressif/esp-tflite-micro), kèm FlatBuffers | tải bằng `scripts/fetch-deps.sh` | Apache 2.0 |
| [ESPMicroSpeechFeatures](https://github.com/kahrendt/ESPMicroSpeechFeatures), kèm KISS FFT | tải bằng `scripts/fetch-deps.sh` | Apache 2.0, BSD 3-Clause |
| Model "Alexa" v2 của [micro-wake-word-models](https://github.com/esphome/micro-wake-word-models) (Kevin Ahrendt) | `models/alexa.tflite` | Apache 2.0, `models/LICENSE` |
| File thử của [pymicro-wakeword](https://github.com/OHF-Voice/pymicro-wakeword) | `tests/wav/alexa.wav` | Apache 2.0 |
| [CivetWeb](https://github.com/civetweb/civetweb), sau v1.16 | tải bằng `scripts/fetch-deps.sh` | MIT |
| [cJSON](https://github.com/DaveGamble/cJSON) | `third_party/cjson` | MIT |
| Font Montserrat | `fonts/Montserrat-Medium.ttf` | SIL OFL 1.1, `fonts/OFL.txt` |
| Material Design Icons 7.4.47, bản cắt gọn | `fonts/mdi-subset.ttf` | Apache 2.0, `fonts/MDI-LICENSE` |
