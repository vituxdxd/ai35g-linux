#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
#include <fcntl.h>
#include <string.h>
#include <sys/reboot.h>
#include <linux/reboot.h>
#include <sys/syscall.h>
#include <sys/stat.h>
#include <errno.h>

static void klog(const char *s)
{
	int f = open("/dev/kmsg", O_WRONLY);
	if (f >= 0) {
		write(f, s, strlen(s));
		close(f);
	}
}

int main(int argc, char **argv)
{
	int timeout = argc > 1 ? atoi(argv[1]) : 120;
	const char *flag = argc > 2 ? argv[2] : "/sdcard/adb_ok";
	int bcb = open("/dev/mmcblk0p4", O_WRONLY);
	int sysrq = open("/proc/sysrq-trigger", O_WRONLY);

	sleep(timeout);
	if (access(flag, F_OK) == 0) {
		klog("AI35G-WD: disarmed (adb flag present)\n");
		return 0;
	}
	klog("AI35G-WD: FIRED: no adb flag; recovering to TWRP\n");
	if (bcb >= 0) {
		const char *cmd = "boot-recovery";
		if (pwrite(bcb, cmd, strlen(cmd) + 1, 0) < 0)
			klog("AI35G-WD: pwrite BCB failed\n");
		fsync(bcb);
	} else {
		klog("AI35G-WD: open /dev/mmcblk0p4 failed\n");
	}
	sync();
	sleep(1);
	if (sysrq >= 0)
		write(sysrq, "b", 1);
	for (int i = 0; i < 5; i++) {
		syscall(SYS_reboot, LINUX_REBOOT_MAGIC1, LINUX_REBOOT_MAGIC2,
			LINUX_REBOOT_CMD_RESTART, NULL);
		sleep(1);
	}
	return 0;
}
