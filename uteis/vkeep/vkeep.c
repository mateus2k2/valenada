// vkeep.c — keep the GC0406 cameras STREAMING so their DMA keeps filling the
// CMA buffers (read by the r8frame kernel module / the /dev/mem tap). Runs until
// SIGTERM/SIGINT. Used for the daemon's on-demand "active" camera mode.
//
// This build also (a) ENUMERATES the sensor's V4L2 controls to stderr on open,
// and (b) raises exposure/gain for a brighter picture when env R8_BRIGHTEN=1
// (and optional R8_EXPOSURE / R8_GAIN override the target values).
//
// Build: zig cc -target arm-linux-musleabihf -static -O2 vkeep.c -o vkeep
// Run  : ./vkeep [/dev/video0] [/dev/video1]
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <fcntl.h>
#include <unistd.h>
#include <errno.h>
#include <signal.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/select.h>
#include <linux/videodev2.h>

static volatile int g_run = 1;
static void on_sig(int s) { (void)s; g_run = 0; }

static int xioctl(int fd, unsigned long req, void *arg) {
    int r;
    do { r = ioctl(fd, req, arg); } while (r == -1 && errno == EINTR);
    return r;
}

typedef struct {
    int fd;
    void *bufs[8];
    size_t len[8];
    int nbuf;
} Dev;

// Print every control the device exposes (id, name, range, current value).
static void dump_ctrls(int fd, const char *path) {
    struct v4l2_queryctrl q;
    memset(&q, 0, sizeof q);
    q.id = V4L2_CTRL_FLAG_NEXT_CTRL;
    int n = 0;
    while (xioctl(fd, VIDIOC_QUERYCTRL, &q) == 0) {
        if (!(q.flags & V4L2_CTRL_FLAG_DISABLED)) {
            struct v4l2_control c;
            memset(&c, 0, sizeof c);
            c.id = q.id;
            int cur = (xioctl(fd, VIDIOC_G_CTRL, &c) == 0) ? c.value : -999999;
            fprintf(stderr,
                "[ctrl] %s id=0x%08x type=%d name='%s' min=%d max=%d step=%d def=%d cur=%d\n",
                path, q.id, q.type, q.name, q.minimum, q.maximum, q.step,
                q.default_value, cur);
            n++;
        }
        q.id |= V4L2_CTRL_FLAG_NEXT_CTRL;
    }
    if (n == 0)
        fprintf(stderr, "[ctrl] %s: no controls (NEXT_CTRL unsupported?)\n", path);
}

static int set_ctrl(int fd, unsigned int id, int val, const char *tag) {
    struct v4l2_control c;
    memset(&c, 0, sizeof c);
    c.id = id;
    c.value = val;
    if (xioctl(fd, VIDIOC_S_CTRL, &c) < 0) {
        fprintf(stderr, "[ctrl] set %s (0x%x=%d) FAILED: %s\n", tag, id, val, strerror(errno));
        return -1;
    }
    fprintf(stderr, "[ctrl] set %s (0x%x) = %d\n", tag, id, val);
    return 0;
}

static int envi(const char *k, int dflt) {
    const char *v = getenv(k);
    return v ? atoi(v) : dflt;
}

static void brighten(int fd) {
    // This GC0406 exposes user-class controls: Brightness (0-1023), Exposure
    // (0-4095), Gain (0-480) and Autobrightness. The firmware leaves Exposure=0
    // and Autobrightness on (pinning Brightness ~3), which is why the feed is
    // near-black. Turn auto off and raise exposure + gain.
    set_ctrl(fd, V4L2_CID_AUTOBRIGHTNESS, 0, "AUTOBRIGHTNESS=off");
    int exp = envi("R8_EXPOSURE", 900);
    int gain = envi("R8_GAIN", 320);
    int bri = envi("R8_BRIGHTNESS", -1);
    set_ctrl(fd, V4L2_CID_EXPOSURE, exp, "EXPOSURE");
    set_ctrl(fd, V4L2_CID_GAIN, gain, "GAIN");
    if (bri >= 0)
        set_ctrl(fd, V4L2_CID_BRIGHTNESS, bri, "BRIGHTNESS");
}

static int dev_open(Dev *d, const char *path) {
    d->fd = open(path, O_RDWR);
    if (d->fd < 0) { fprintf(stderr, "[vkeep] open %s: %s\n", path, strerror(errno)); return -1; }

    dump_ctrls(d->fd, path);
    if (envi("R8_BRIGHTEN", 0))
        brighten(d->fd);

    struct v4l2_format fmt;
    memset(&fmt, 0, sizeof fmt);
    fmt.type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
    if (xioctl(d->fd, VIDIOC_G_FMT, &fmt) < 0) { fprintf(stderr, "[vkeep] G_FMT %s: %s\n", path, strerror(errno)); close(d->fd); return -1; }

    struct v4l2_requestbuffers rb;
    memset(&rb, 0, sizeof rb);
    rb.count = 4;
    rb.type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
    rb.memory = V4L2_MEMORY_MMAP;
    if (xioctl(d->fd, VIDIOC_REQBUFS, &rb) < 0) { fprintf(stderr, "[vkeep] REQBUFS %s: %s\n", path, strerror(errno)); close(d->fd); return -1; }
    d->nbuf = rb.count < 8 ? rb.count : 8;

    for (int i = 0; i < d->nbuf; i++) {
        struct v4l2_buffer b;
        memset(&b, 0, sizeof b);
        b.type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
        b.memory = V4L2_MEMORY_MMAP;
        b.index = i;
        if (xioctl(d->fd, VIDIOC_QUERYBUF, &b) < 0) { fprintf(stderr, "[vkeep] QUERYBUF: %s\n", strerror(errno)); close(d->fd); return -1; }
        d->len[i] = b.length;
        d->bufs[i] = mmap(0, b.length, PROT_READ | PROT_WRITE, MAP_SHARED, d->fd, b.m.offset);
        if (d->bufs[i] == MAP_FAILED) { fprintf(stderr, "[vkeep] mmap: %s\n", strerror(errno)); close(d->fd); return -1; }
        if (xioctl(d->fd, VIDIOC_QBUF, &b) < 0) { fprintf(stderr, "[vkeep] QBUF: %s\n", strerror(errno)); close(d->fd); return -1; }
    }
    int type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
    if (xioctl(d->fd, VIDIOC_STREAMON, &type) < 0) { fprintf(stderr, "[vkeep] STREAMON %s: %s\n", path, strerror(errno)); close(d->fd); return -1; }
    // Some sensors reset controls on stream start; re-apply after STREAMON too.
    if (envi("R8_BRIGHTEN", 0))
        brighten(d->fd);
    fprintf(stderr, "[vkeep] %s streaming %ux%u (%d bufs)\n", path, fmt.fmt.pix.width, fmt.fmt.pix.height, d->nbuf);
    return 0;
}

static void dev_pump(Dev *d) {
    struct v4l2_buffer b;
    memset(&b, 0, sizeof b);
    b.type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
    b.memory = V4L2_MEMORY_MMAP;
    if (xioctl(d->fd, VIDIOC_DQBUF, &b) == 0) {
        xioctl(d->fd, VIDIOC_QBUF, &b);
    }
}

static void dev_close(Dev *d) {
    int type = V4L2_BUF_TYPE_VIDEO_CAPTURE;
    xioctl(d->fd, VIDIOC_STREAMOFF, &type);
    for (int i = 0; i < d->nbuf; i++) if (d->bufs[i] && d->bufs[i] != MAP_FAILED) munmap(d->bufs[i], d->len[i]);
    close(d->fd);
}

int main(int argc, char **argv) {
    signal(SIGTERM, on_sig);
    signal(SIGINT, on_sig);
    const char *p0 = argc > 1 ? argv[1] : "/dev/video0";
    const char *p1 = argc > 2 ? argv[2] : "/dev/video1";

    Dev d0, d1;
    memset(&d0, 0, sizeof d0);
    memset(&d1, 0, sizeof d1);
    int o0 = dev_open(&d0, p0) == 0;
    int o1 = dev_open(&d1, p1) == 0;
    if (!o0 && !o1) { fprintf(stderr, "[vkeep] no camera opened\n"); return 1; }

    while (g_run) {
        fd_set fds;
        FD_ZERO(&fds);
        int mx = -1;
        if (o0) { FD_SET(d0.fd, &fds); if (d0.fd > mx) mx = d0.fd; }
        if (o1) { FD_SET(d1.fd, &fds); if (d1.fd > mx) mx = d1.fd; }
        struct timeval tv = {1, 0};
        int r = select(mx + 1, &fds, 0, 0, &tv);
        if (r <= 0) continue;
        if (o0 && FD_ISSET(d0.fd, &fds)) dev_pump(&d0);
        if (o1 && FD_ISSET(d1.fd, &fds)) dev_pump(&d1);
    }

    if (o0) dev_close(&d0);
    if (o1) dev_close(&d1);
    fprintf(stderr, "[vkeep] stopped\n");
    return 0;
}
