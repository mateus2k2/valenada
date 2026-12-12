// SPDX-License-Identifier: GPL-2.0
/*
 * r8frame - deliver completed camera frames straight from the kernel on the
 * Xiaomi S20+ (kernel 4.19.123, ARMv7), without kprobes/ftrace and without
 * userspace ever reading /dev/mem.
 *
 * The camera IRQ handler arobot_video_interrupt() hands each finished frame to
 * vb2_buffer_done() via `bl` at 0xc0389bcc. We inline-patch THAT call site to
 * our hook (using the kernel's own patch_text()); the hook has `vb`, the exact
 * completed vb2_buffer, so it copies the frame out of the capture buffer into a
 * per-camera double buffer and then tail-calls the real vb2_buffer_done.
 *
 * Userspace: open /dev/r8frame, write one byte (0|1) to pick the camera, then
 * poll()+read() to get the latest GREY frame for that camera (680x380 = 258400
 * bytes for cam0, 800x480 = 384000 for cam1). No scanning, no tear-picking, no
 * /dev/mem - the frame is the exact completed buffer, delivered on its event.
 *
 * Firmware-specific addresses/offsets are from the vmlinux RE; the patch site is
 * re-checked against the known original instruction before patching.
 */

#include <linux/module.h>
#include <linux/kernel.h>
#include <linux/init.h>
#include <linux/device.h>
#include <linux/platform_device.h>
#include <linux/miscdevice.h>
#include <linux/fs.h>
#include <linux/poll.h>
#include <linux/wait.h>
#include <linux/spinlock.h>
#include <linux/slab.h>
#include <linux/vmalloc.h>
#include <linux/mm.h>
#include <linux/delay.h>
#include <linux/rcupdate.h>
#include <linux/string.h>
#include <linux/uaccess.h>

/* --- firmware-specific addresses (vmlinux RE / kallsyms) ------------------ */
#define CALLSITE_ADDR    0xc0389bccUL
#define ORIG_BL_INSN     0xebffe689u
#define VB2_DONE_ADDR    0xc03835f8UL
#define PATCH_TEXT_ADDR  0xc010d0fcUL
#define VB2_PLANE_VADDR  0xc0382eb0UL
/* vb->vb2_queue lives at platform drvdata + 0x348 (verified against the live
 * hook: q=drvdata+0x348 for both cameras). */
#define QUEUE_FROM_DRVDATA(d) ((void *)((char *)(d) + 0x348))

typedef void (*vb2_done_fn)(void *vb, unsigned int state);
typedef void (*patch_text_fn)(void *addr, unsigned int insn);
typedef void *(*plane_vaddr_fn)(void *vb, unsigned int plane);

static const vb2_done_fn    real_vb2_buffer_done = (vb2_done_fn)VB2_DONE_ADDR;
static const patch_text_fn  k_patch_text         = (patch_text_fn)PATCH_TEXT_ADDR;
static const plane_vaddr_fn k_vb2_plane_vaddr    = (plane_vaddr_fn)VB2_PLANE_VADDR;

struct cam_spec {
	const char *dev_name;
	u32 frame; /* GREY frame size = w*h */
};
static const struct cam_spec CAMS[] = {
	{ "40056000.video0", 680 * 380 },
	{ "40064000.video1", 800 * 480 },
};
#define NCAM ((int)ARRAY_SIZE(CAMS))

/* --- per-camera double-buffered latest frame ------------------------------ */
static void *qptr[NCAM];        /* each camera's vb2_queue, for identity */
static u8   *fb[NCAM][2];       /* double buffer */
static int   front[NCAM];       /* readable buffer index */
static u32   fseq[NCAM];        /* bumped on each completed frame */
static DEFINE_SPINLOCK(ev_lock);
static DECLARE_WAIT_QUEUE_HEAD(ev_wq);
static bool patched;

/* Per-open state packed into file->private_data (no allocation, so we avoid the
 * slab-tracing kmalloc symbols this kernel doesn't export): camera in bit 0,
 * last-seen sequence in bits 1..31 (31-bit wrap is fine for change detection). */
#define FD_CAM(f)      ((u32)(uintptr_t)(f)->private_data & 1u)
#define FD_SEQ(f)      ((u32)(uintptr_t)(f)->private_data >> 1)
#define FD_PACK(c, s)  ((void *)(uintptr_t)((((u32)(s) & 0x7fffffffu) << 1) | ((c) & 1u)))

/*
 * The hook: hard-IRQ context, r0=vb (struct vb2_buffer*, which begins with
 * `struct vb2_queue *vb2_queue`), r1=state. Copy the completed frame into the
 * back buffer, flip, wake, then chain the real vb2_buffer_done.
 */
static void hook_vb2_buffer_done(void *vb, unsigned int state)
{
	void *q = *(void **)vb;
	int i, cam = -1;

	for (i = 0; i < NCAM; i++)
		if (qptr[i] == q) { cam = i; break; }

	if (cam >= 0) {
		void *src = k_vb2_plane_vaddr(vb, 0);

		if (src) {
			int back = front[cam] ^ 1;

			memcpy(fb[cam][back], src, CAMS[cam].frame);
			smp_wmb();
			front[cam] = back;
			fseq[cam]++;
			wake_up_interruptible(&ev_wq);
		}
	}

	real_vb2_buffer_done(vb, state);
}

static u32 arm_bl(unsigned long cs, unsigned long tgt)
{
	return 0xEB000000u | (((tgt - (cs + 8)) >> 2) & 0x00FFFFFFu);
}

/* --- /dev/r8frame --------------------------------------------------------- */
static int r8_open(struct inode *ino, struct file *f)
{
	f->private_data = FD_PACK(0, READ_ONCE(fseq[0]));
	return 0;
}

/* write one byte to select the camera (0 or 1) */
static ssize_t r8_write(struct file *f, const char __user *buf, size_t len, loff_t *off)
{
	u8 b;
	u32 cam;

	if (len < 1)
		return -EINVAL;
	if (get_user(b, buf))
		return -EFAULT;
	cam = b % NCAM;
	f->private_data = FD_PACK(cam, READ_ONCE(fseq[cam]));
	return len;
}

/* read the selected camera's latest frame (exactly `frame` bytes) */
static ssize_t r8_read(struct file *f, char __user *buf, size_t len, loff_t *off)
{
	u32 cam = FD_CAM(f);
	u32 sz = CAMS[cam].frame;
	int idx;

	if (len < sz)
		return -EINVAL;
	idx = READ_ONCE(front[cam]);
	smp_rmb();
	if (copy_to_user(buf, fb[cam][idx], sz))
		return -EFAULT;
	f->private_data = FD_PACK(cam, READ_ONCE(fseq[cam]));
	return sz;
}

static __poll_t r8_poll(struct file *f, struct poll_table_struct *pt)
{
	u32 cam = FD_CAM(f);

	poll_wait(f, &ev_wq, pt);
	if (FD_SEQ(f) != (READ_ONCE(fseq[cam]) & 0x7fffffffu))
		return POLLIN | POLLRDNORM;
	return 0;
}

static const struct file_operations r8_fops = {
	.owner  = THIS_MODULE,
	.open   = r8_open,
	.read   = r8_read,
	.write  = r8_write,
	.poll   = r8_poll,
	.llseek = noop_llseek,
};

static struct miscdevice r8_misc = {
	.minor = MISC_DYNAMIC_MINOR,
	.name  = "r8frame",
	.fops  = &r8_fops,
};

static int resolve_cameras(void)
{
	int i, found = 0;

	for (i = 0; i < NCAM; i++) {
		struct device *dev =
			bus_find_device_by_name(&platform_bus_type, NULL, CAMS[i].dev_name);
		void *drvdata;

		if (!dev) {
			pr_warn("r8frame: %s not found\n", CAMS[i].dev_name);
			continue;
		}
		drvdata = dev_get_drvdata(dev);
		put_device(dev);
		if (!drvdata) {
			pr_warn("r8frame: %s no drvdata\n", CAMS[i].dev_name);
			continue;
		}
		qptr[i] = QUEUE_FROM_DRVDATA(drvdata);
		pr_info("r8frame: cam%d %s queue=%px frame=%u\n",
			i, CAMS[i].dev_name, qptr[i], CAMS[i].frame);
		found++;
	}
	return found;
}

static void free_buffers(void)
{
	int i, j;

	for (i = 0; i < NCAM; i++)
		for (j = 0; j < 2; j++) {
			vfree(fb[i][j]);
			fb[i][j] = NULL;
		}
}

static int __init r8frame_init(void)
{
	unsigned long hook = (unsigned long)&hook_vb2_buffer_done;
	long reach = (long)(hook - CALLSITE_ADDR);
	u32 cur, newbl;
	int i, j, ret;

	cur = *(volatile u32 *)CALLSITE_ADDR;
	if (cur != ORIG_BL_INSN) {
		pr_err("r8frame: call site 0x%08x != 0x%08x; refusing\n", cur, ORIG_BL_INSN);
		return -EINVAL;
	}
	if (reach > 0x01FFFFFF || reach < -0x02000000) {
		pr_err("r8frame: hook out of bl range\n");
		return -ERANGE;
	}
	if (!resolve_cameras()) {
		pr_err("r8frame: no cameras resolved\n");
		return -ENODEV;
	}
	for (i = 0; i < NCAM; i++)
		for (j = 0; j < 2; j++) {
			fb[i][j] = vzalloc(CAMS[i].frame);
			if (!fb[i][j]) {
				free_buffers();
				return -ENOMEM;
			}
		}

	ret = misc_register(&r8_misc);
	if (ret) {
		free_buffers();
		return ret;
	}

	newbl = arm_bl(CALLSITE_ADDR, hook);
	pr_info("r8frame: patching 0x%08lx: 0x%08x -> 0x%08x\n", CALLSITE_ADDR, cur, newbl);
	k_patch_text((void *)CALLSITE_ADDR, newbl);
	patched = true;

	pr_info("r8frame: frame delivery active, /dev/r8frame ready\n");
	return 0;
}

static void __exit r8frame_exit(void)
{
	if (patched) {
		k_patch_text((void *)CALLSITE_ADDR, ORIG_BL_INSN);
		synchronize_rcu();
		mdelay(50);
	}
	misc_deregister(&r8_misc);
	free_buffers();
	pr_info("r8frame: unloaded\n");
}

module_init(r8frame_init);
module_exit(r8frame_exit);

MODULE_LICENSE("GPL");
MODULE_AUTHOR("Valenada");
MODULE_DESCRIPTION("Kernel-side camera frame delivery for the S20+ r8-video driver");
