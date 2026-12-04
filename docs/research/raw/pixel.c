/* Private headless output observer. Block on damaged frames and inspect center pixel. */
#define _GNU_SOURCE
#include "capture.h"
#include "pointer.h"
#include <assert.h>
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>

static struct zwlr_virtual_pointer_manager_v1 *pointer_manager;
static struct wl_seat *seat;
static struct wl_shm *shm;
static struct wl_output *output;
static struct zwlr_screencopy_manager_v1 *manager;
static struct wl_buffer *buffer;
static unsigned char *pixels;
static unsigned stride, height, width;
static int complete;
static void global(void *data, struct wl_registry *reg, uint32_t id,
                   const char *type, uint32_t ver) {
    if (!strcmp(type,"zwlr_virtual_pointer_manager_v1"))
        pointer_manager = wl_registry_bind(reg,id,&zwlr_virtual_pointer_manager_v1_interface,1);
    if (!strcmp(type,"wl_seat")) seat = wl_registry_bind(reg,id,&wl_seat_interface,1);
    if (!strcmp(type, "wl_shm"))
        shm = wl_registry_bind(reg, id, &wl_shm_interface, 1);
    if (!strcmp(type, "wl_output"))
        output = wl_registry_bind(reg, id, &wl_output_interface, 1);
    if (!strcmp(type, "zwlr_screencopy_manager_v1") && ver >= 2)
        manager = wl_registry_bind(reg, id, &zwlr_screencopy_manager_v1_interface, 2);
}
static void removed(void *data, struct wl_registry *reg, uint32_t id) {}
static const struct wl_registry_listener registry_listener = {global, removed};

static void allocate(void *data, struct zwlr_screencopy_frame_v1 *frame, uint32_t format,
                     uint32_t w, uint32_t h, uint32_t pitch) {
    assert(pitch >= w * 4);
    int fd = memfd_create("de-eval-pixel", MFD_CLOEXEC);
    size_t len = (size_t)pitch * h;
    assert(fd >= 0 && !ftruncate(fd, len));
    pixels = mmap(NULL, len, PROT_READ, MAP_SHARED, fd, 0);
    assert(pixels != MAP_FAILED);
    struct wl_shm_pool *pool = wl_shm_create_pool(shm, fd, len);
    buffer = wl_shm_pool_create_buffer(pool, 0, w, h, pitch, format);
    wl_shm_pool_destroy(pool);
    close(fd);
    stride = pitch;
    height = h;
    width = w;
    zwlr_screencopy_frame_v1_copy_with_damage(frame, buffer);
}
static void flags(void *data, struct zwlr_screencopy_frame_v1 *frame, uint32_t value) {}
static void damage(void *data, struct zwlr_screencopy_frame_v1 *frame,
                   uint32_t x, uint32_t y, uint32_t w, uint32_t h) {}
static void ready(void *data, struct zwlr_screencopy_frame_v1 *frame,
                  uint32_t hi, uint32_t lo, uint32_t ns) {
    struct timespec now;
    clock_gettime(CLOCK_REALTIME, &now);
    uint32_t pixel;
    memcpy(&pixel, pixels + (height / 2) * stride + (width / 2) * 4, sizeof(pixel));
    printf("%lld %" PRIu32 "\n", (long long)now.tv_sec * 1000000000 + now.tv_nsec, pixel);
    fflush(stdout);
    complete = 1;
}
static void failed(void *data, struct zwlr_screencopy_frame_v1 *frame) { exit(3); }
static const struct zwlr_screencopy_frame_v1_listener listener =
    {.buffer=allocate, .flags=flags, .ready=ready, .failed=failed, .damage=damage};
int main(void) {
    /* Only accept a socket inside the scratch runtime supplied by the harness. */
    const char *runtime = getenv("XDG_RUNTIME_DIR"), *socket = getenv("WAYLAND_DISPLAY");
    assert(runtime && !strncmp(runtime,"/tmp/",5) && socket && !strchr(socket,'/'));
    struct wl_display *d = wl_display_connect(NULL);
    assert(d);
    struct wl_registry *reg = wl_display_get_registry(d);
    wl_registry_add_listener(reg, &registry_listener, NULL);
    wl_display_roundtrip(d);
    assert(manager && shm && output);
    if (getenv("FOCUS_NESTED")) {
        assert(pointer_manager && seat);
        struct zwlr_virtual_pointer_v1 *ptr =
            zwlr_virtual_pointer_manager_v1_create_virtual_pointer(pointer_manager,seat);
        wl_display_roundtrip(d);
        usleep(200000);
        zwlr_virtual_pointer_v1_motion_absolute(ptr,0,160,140,1280,720);
        zwlr_virtual_pointer_v1_frame(ptr);
        wl_display_roundtrip(d);
        usleep(150000);
        zwlr_virtual_pointer_v1_button(ptr,1,0x110,1);
        zwlr_virtual_pointer_v1_frame(ptr);
        zwlr_virtual_pointer_v1_button(ptr,2,0x110,0);
        zwlr_virtual_pointer_v1_frame(ptr);
        wl_display_roundtrip(d);
    }
    for (;;) {
        /* Sample an 8x8 region inside the terminal on the 1280x720 virtual output. */
        struct zwlr_screencopy_frame_v1 *f =
            zwlr_screencopy_manager_v1_capture_output_region(manager, 0, output, 156,136,8,8);
        complete = 0;
        zwlr_screencopy_frame_v1_add_listener(f, &listener, NULL);
        while (!complete && wl_display_dispatch(d) >= 0) {}
        if (!complete) return 4;
        zwlr_screencopy_frame_v1_destroy(f);
        wl_buffer_destroy(buffer);
        munmap(pixels, (size_t)stride * height);
    }
}
