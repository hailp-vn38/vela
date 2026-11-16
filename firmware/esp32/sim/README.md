# UI simulator (SDL2)

Compiles the real `LcdDisplay`/`LvglDisplay` code from `main/display` against ESP-IDF
shims (`shim/`) and renders it in an SDL2 window. Only the UI is simulated.

```bash
brew install sdl2 cmake
cmake -S sim -B /tmp/vela-sim -DCMAKE_BUILD_TYPE=Release
cmake --build /tmp/vela-sim -j8
/tmp/vela-sim/vela_ui_sim                 # interactive, plays the demo script in sim_main.cc
/tmp/vela-sim/vela_ui_sim --shot out.bmp  # headless-ish: save a frame at t=5.5s and exit
```

Options: `-DSIM_WIDTH=240 -DSIM_HEIGHT=320 -DSIM_FONT_SIZE=20_4` (match the board's `BUILTIN_*_FONT`).
Edit `script[]` in `sim_main.cc` to try other states, emotions and messages.
Needs `managed_components/` (run an ESP-IDF build once to fetch them).
