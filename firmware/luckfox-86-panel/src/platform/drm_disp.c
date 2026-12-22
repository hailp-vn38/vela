#ifdef APP_BOARD
/* Driver hiển thị DRM tối giản cho LVGL, gọi thẳng ioctl của kernel (không cần libdrm,
 * vì Debian không có libdrm.a để liên kết tĩnh).
 *
 * Vì sao dùng DRM thay fbdev: fbdev ghi thẳng vào ảnh đang được quét ra màn nên vật chạy
 * nhanh có thể bị "xé hình". DRM cho 2 bộ đệm khung + page flip đồng bộ vsync: vẽ vào bộ
 * đệm ẩn, rồi xin đổi đúng lúc màn quét xong một lượt.
 *
 * Cách làm:
 *   - LVGL vẽ (chế độ DIRECT) vào `shadow`, một ảnh 720x720 trong RAM thường (CPU đọc nhanh;
 *     bộ đệm DRM là bộ nhớ write-combine, đọc chậm nên không vẽ thẳng vào đó).
 *   - Hết một khung: chép các vùng thay đổi của khung này + khung trước (vì bộ đệm ẩn đang
 *     chứa ảnh của 2 khung trước) từ shadow sang bộ đệm ẩn, gọi PAGE_FLIP, chờ sự kiện flip.
 * Lớp hiển thị duy nhất của VOP nhận XRGB8888 (XR24) - đúng định dạng 32 bit của LVGL. */
#include "drm_disp.h"
#include "src/display/lv_display_private.h"
#include "src/misc/lv_area_private.h"
#include <drm/drm.h>
#include <errno.h>
#include <signal.h>
#include <fcntl.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

#define MAX_AREAS LV_INV_BUF_SIZE

typedef struct { uint32_t handle, fb_id, pitch; uint64_t size; uint8_t *map; } dumb_t;

static int fd = -1;
static uint32_t crtc_id, conn_id;
static struct drm_mode_modeinfo mode;
static dumb_t bufs[2];
static int front;                   /* bộ đệm đang hiện */
static uint8_t *shadow;
static int W, H;
static lv_area_t cur[MAX_AREAS], prev[MAX_AREAS];
static int ncur, nprev;
static bool cur_full, prev_full = true;
static uint32_t flips, flip_fail;
/* thống kê thời gian (µs) cho drm_disp_stats(): vẽ (từ lúc bắt đầu khung tới flush cuối), chép, chờ vsync */
static uint64_t st_render, st_copy, st_wait, st_frames, st_copy_px, t_frame0;
static uint64_t us(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return (uint64_t)t.tv_sec * 1000000u + t.tv_nsec / 1000; }
static void refr_start(lv_event_t *e) { (void)e; t_frame0 = us(); }
void drm_disp_stats(char *out, int len)
{
    if (!st_frames) { snprintf(out, (size_t)len, "drm: chưa có khung"); return; }
    snprintf(out, (size_t)len, "drm: %llu khung, vẽ %.1f ms, chép %.1f ms (%.0f%% màn), chờ vsync %.1f ms /khung",
             (unsigned long long)st_frames, st_render / 1000.0 / st_frames, st_copy / 1000.0 / st_frames,
             st_copy_px * 100.0 / st_frames / (W * H), st_wait / 1000.0 / st_frames);
    st_render = st_copy = st_wait = st_frames = st_copy_px = 0;
}
static volatile sig_atomic_t want_shot;
static bool hold;                   /* drm_disp_hold(): bỏ qua flush của LVGL (không chép, không flip) */
static uint32_t held_drops;

/* Chụp màn hình khi dùng DRM: /dev/fb0 không còn là ảnh đang hiện, nên
 * `kill -USR1 <pid>` -> app ghi ảnh hiện tại (BGRX 720x720) ra /tmp/screen.raw */
static void on_usr1(int sig) { (void)sig; want_shot = 1; }
static void shot_timer(lv_timer_t *t)
{
    (void)t;
    if (!want_shot) return;
    want_shot = 0;
    FILE *f = fopen("/tmp/screen.raw.tmp", "wb");
    if (!f) return;
    fwrite(shadow, 4, (size_t)W * H, f);
    fclose(f);
    rename("/tmp/screen.raw.tmp", "/tmp/screen.raw");
}

/* Ảnh đang hiện (bản sao trong RAM của bộ đệm DRM, BGRX). Chỉ gọi trên luồng LVGL. */
const uint8_t *drm_disp_frame(int *w, int *h)
{
    if (!shadow) return NULL;
    *w = W; *h = H;
    return shadow;
}

static int xioctl(unsigned long req, void *arg)
{
    int r;
    do r = ioctl(fd, req, arg); while (r == -1 && (errno == EINTR || errno == EAGAIN));
    return r;
}

static bool pick_output(void)
{
    struct drm_mode_card_res res = {0};
    if (xioctl(DRM_IOCTL_MODE_GETRESOURCES, &res)) return false;
    uint32_t conns[8] = {0}, crtcs[8] = {0};
    if (res.count_connectors > 8) res.count_connectors = 8;
    if (res.count_crtcs > 8) res.count_crtcs = 8;
    res.count_fbs = res.count_encoders = 0;
    res.connector_id_ptr = (uintptr_t)conns;
    res.crtc_id_ptr = (uintptr_t)crtcs;
    if (xioctl(DRM_IOCTL_MODE_GETRESOURCES, &res)) return false;

    for (uint32_t i = 0; i < res.count_connectors; i++) {
        struct drm_mode_get_connector c = { .connector_id = conns[i] };
        if (xioctl(DRM_IOCTL_MODE_GETCONNECTOR, &c)) continue;
        if (c.connection != 1 || c.count_modes == 0) continue;     /* 1 = đã kết nối */
        struct drm_mode_modeinfo modes[16];
        uint32_t encs[8];
        if (c.count_modes > 16) c.count_modes = 16;
        if (c.count_encoders > 8) c.count_encoders = 8;
        c.count_props = 0;
        c.modes_ptr = (uintptr_t)modes;
        c.encoders_ptr = (uintptr_t)encs;
        if (xioctl(DRM_IOCTL_MODE_GETCONNECTOR, &c)) continue;
        mode = modes[0];                                            /* chế độ ưu tiên */
        conn_id = conns[i];
        crtc_id = res.count_crtcs ? crtcs[0] : 0;
        if (c.encoder_id) {
            struct drm_mode_get_encoder e = { .encoder_id = c.encoder_id };
            if (!xioctl(DRM_IOCTL_MODE_GETENCODER, &e) && e.crtc_id) crtc_id = e.crtc_id;
        }
        return crtc_id != 0;
    }
    return false;
}

static bool create_dumb(dumb_t *b)
{
    struct drm_mode_create_dumb c = { .width = (uint32_t)W, .height = (uint32_t)H, .bpp = 32 };
    if (xioctl(DRM_IOCTL_MODE_CREATE_DUMB, &c)) return false;
    b->handle = c.handle; b->pitch = c.pitch; b->size = c.size;
    struct drm_mode_fb_cmd f = { .width = (uint32_t)W, .height = (uint32_t)H, .pitch = c.pitch,
                                 .bpp = 32, .depth = 24, .handle = c.handle };
    if (xioctl(DRM_IOCTL_MODE_ADDFB, &f)) return false;
    b->fb_id = f.fb_id;
    struct drm_mode_map_dumb m = { .handle = c.handle };
    if (xioctl(DRM_IOCTL_MODE_MAP_DUMB, &m)) return false;
    b->map = mmap(NULL, (size_t)c.size, PROT_READ | PROT_WRITE, MAP_SHARED, fd, (off_t)m.offset);
    if (b->map == MAP_FAILED) { b->map = NULL; return false; }
    memset(b->map, 0, (size_t)c.size);
    return true;
}

static void copy_area(dumb_t *dst, const lv_area_t *a)
{
    st_copy_px += (uint64_t)lv_area_get_size(a);
    int x1 = LV_MAX(a->x1, 0), x2 = LV_MIN(a->x2, W - 1);
    int y1 = LV_MAX(a->y1, 0), y2 = LV_MIN(a->y2, H - 1);
    if (x2 < x1 || y2 < y1) return;
    size_t len = (size_t)(x2 - x1 + 1) * 4;
    for (int y = y1; y <= y2; y++)
        memcpy(dst->map + (size_t)y * dst->pitch + (size_t)x1 * 4, shadow + ((size_t)y * W + x1) * 4, len);
}

static void wait_flip(void)
{
    struct pollfd p = { .fd = fd, .events = POLLIN };
    char ev[256];
    if (poll(&p, 1, 100) > 0) (void)read(fd, ev, sizeof(ev));   /* sự kiện DRM_EVENT_FLIP_COMPLETE */
}

static void flush_cb(lv_display_t *disp, const lv_area_t *area, uint8_t *px_map)
{
    (void)px_map;
    if (hold) {                     /* đang tự ghép khung: LVGL vẽ vào shadow nhưng không lên màn */
        if (lv_display_flush_is_last(disp)) { held_drops++; ncur = 0; cur_full = false; prev_full = true; }
        lv_display_flush_ready(disp);
        return;
    }
    if (ncur < MAX_AREAS) cur[ncur++] = *area; else cur_full = true;

    if (lv_display_flush_is_last(disp)) {
        uint64_t t1 = us();
        st_render += t1 - t_frame0;
        dumb_t *back = &bufs[!front];
        lv_area_t all = { 0, 0, W - 1, H - 1 };
        if (cur_full || prev_full) copy_area(back, &all);
        else {
            /* vùng của khung trước chỉ cần chép nếu không nằm trọn trong vùng nào của khung này
             * (khi trượt cả màn, khung này phủ hết -> tiết kiệm một lần chép 2 MB) */
            for (int i = 0; i < nprev; i++) {
                bool covered = false;
                for (int j = 0; j < ncur && !covered; j++) covered = lv_area_is_in(&prev[i], &cur[j], 0);
                if (!covered) copy_area(back, &prev[i]);
            }
            for (int i = 0; i < ncur; i++) copy_area(back, &cur[i]);
        }
        struct drm_mode_crtc_page_flip f = { .crtc_id = crtc_id, .fb_id = back->fb_id,
                                             .flags = DRM_MODE_PAGE_FLIP_EVENT };
        uint64_t t2 = us();
        st_copy += t2 - t1;
        if (xioctl(DRM_IOCTL_MODE_PAGE_FLIP, &f) == 0) {
            wait_flip();
            st_wait += us() - t2; st_frames++;                 /* chặn tới vsync: tối đa ~20 ms ở 49 Hz */
            front = !front;
            flips++;
            memcpy(prev, cur, sizeof(cur));
            nprev = ncur; prev_full = cur_full;
        } else {
            /* flip lỗi: ghi luôn vào bộ đệm đang hiện để không mất hình */
            if (flip_fail++ < 3) fprintf(stderr, "drm: page flip lỗi (%s)\n", strerror(errno));
            copy_area(&bufs[front], &all);
            prev_full = true;
        }
        ncur = 0; cur_full = false;
    }
    lv_display_flush_ready(disp);
}

uint32_t drm_disp_hold(bool on)
{
    uint32_t n = held_drops;
    hold = on;
    held_drops = 0;
    if (!on) prev_full = true;      /* lần flush kế tiếp chép toàn màn */
    return n;
}

/* ---------- ghép khung trực tiếp (dùng cho hiệu ứng trượt toàn màn) ---------- */
bool drm_disp_active(void) { return fd >= 0; }

void drm_disp_compose_slide(const uint8_t *bg, uint32_t bg_stride,
                            const uint8_t *top, uint32_t top_stride, int top_y)
{
    if (fd < 0) return;
    dumb_t *back = &bufs[!front];
    uint64_t t1 = us();
    for (int y = 0; y < H; y++) {
        const uint8_t *src = (y >= top_y && y < top_y + H) ? top + (size_t)(y - top_y) * top_stride
                                                           : bg + (size_t)y * bg_stride;
        memcpy(back->map + (size_t)y * back->pitch, src, (size_t)W * 4);
    }
    struct drm_mode_crtc_page_flip f = { .crtc_id = crtc_id, .fb_id = back->fb_id,
                                         .flags = DRM_MODE_PAGE_FLIP_EVENT };
    uint64_t t2 = us();
    st_copy += t2 - t1; st_copy_px += (uint64_t)W * H;
    if (xioctl(DRM_IOCTL_MODE_PAGE_FLIP, &f) == 0) {
        wait_flip();
        st_wait += us() - t2; st_frames++;
        front = !front;
    }
    prev_full = true;     /* hai bộ đệm DRM không còn khớp shadow: lần flush tới chép toàn màn */
}

void drm_disp_compose_rows(drm_row_fn fn, void *ud)
{
    if (fd < 0) return;
    static uint8_t row[4096 * 4] __attribute__((aligned(16)));
    dumb_t *back = &bufs[!front];
    uint64_t t1 = us();
    for (int y = 0; y < H; y++) {
        fn(y, row, ud);                                  /* tạo hàng trong RAM thường (đọc nhanh) */
        memcpy(back->map + (size_t)y * back->pitch, row, (size_t)W * 4);   /* ghi tuần tự vào WC */
    }
    struct drm_mode_crtc_page_flip f = { .crtc_id = crtc_id, .fb_id = back->fb_id,
                                         .flags = DRM_MODE_PAGE_FLIP_EVENT };
    uint64_t t2 = us();
    st_copy += t2 - t1; st_copy_px += (uint64_t)W * H;
    if (xioctl(DRM_IOCTL_MODE_PAGE_FLIP, &f) == 0) {
        wait_flip();
        st_wait += us() - t2; st_frames++;
        front = !front;
    }
    prev_full = true;
}

lv_display_t *drm_disp_create(const char *path)
{
    fd = open(path, O_RDWR | O_CLOEXEC);
    if (fd < 0) return NULL;
    ioctl(fd, DRM_IOCTL_SET_MASTER, 0);              /* có thể đã là master, bỏ qua lỗi */
    if (!pick_output()) goto fail;
    W = mode.hdisplay; H = mode.vdisplay;
    if (!create_dumb(&bufs[0]) || !create_dumb(&bufs[1])) goto fail;

    struct drm_mode_crtc c = { .crtc_id = crtc_id, .fb_id = bufs[0].fb_id,
                               .set_connectors_ptr = (uintptr_t)&conn_id, .count_connectors = 1,
                               .mode = mode, .mode_valid = 1 };
    if (xioctl(DRM_IOCTL_MODE_SETCRTC, &c)) goto fail;
    front = 0;

    shadow = malloc((size_t)W * H * 4);
    if (!shadow) goto fail;
    memset(shadow, 0, (size_t)W * H * 4);
    lv_display_t *d = lv_display_create(W, H);
    lv_display_set_color_format(d, LV_COLOR_FORMAT_XRGB8888);
    lv_display_set_buffers(d, shadow, NULL, (uint32_t)W * H * 4, LV_DISPLAY_RENDER_MODE_DIRECT);
    lv_display_set_flush_cb(d, flush_cb);
    /* Nhịp vẽ theo vsync: page flip đã chặn tới vsync, nên cho bộ hẹn giờ vẽ và hoạt ảnh
     * chạy 5 ms thay vì 20 ms. Với 20 ms (lệch nhịp màn 20,5 ms) khung hay bị lỡ một vsync
     * -> nhịp 20/40 ms xen kẽ, nhìn giật. */
    lv_timer_set_period(lv_display_get_refr_timer(d), 5);
    lv_timer_set_period(lv_anim_get_timer(), 5);
    signal(SIGUSR1, on_usr1);
    lv_display_add_event_cb(d, refr_start, LV_EVENT_REFR_START, NULL);
    lv_timer_create(shot_timer, 100, NULL);
    fprintf(stderr, "drm: %dx%d @%u Hz, crtc %u, connector %u, 2 bộ đệm + page flip\n",
            W, H, mode.vrefresh, crtc_id, conn_id);
    return d;
fail:
    fprintf(stderr, "drm: không khởi tạo được (%s), dùng fbdev\n", strerror(errno));
    close(fd); fd = -1;
    return NULL;
}
#endif
