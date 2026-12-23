#!/bin/sh
# ai35g rootfs-boot initramfs for Linux 7.4.0.
# Mounts userdata (mmcblk0p38 F2FS), loop-mounts asteroidos.ext4 and
# switch_root's into the AsteroidOS systemd.  A background watchdog writes
# the BCB boot-recovery and reboots to TWRP if adb does not come up within
# 120 s (touch /tmp/adb_ok from adb to disarm it).

say() {
	echo "AI35G-ROOTFS: $*" > /dev/kmsg 2>/dev/null || echo "AI35G-ROOTFS: $*"
}

export PATH=/bin:/sbin:/usr/bin:/usr/sbin
export HOME=/

mount -t proc proc /proc
mount -t sysfs sys /sys
mkdir -p /dev /proc /sys /run /tmp /sdcard /rootfs /config /mnt
mount -t devtmpfs -o mode=0755,nr_inodes=0 devtmpfs /dev
mkdir -p /dev/pts
mount -t devpts devpts /dev/pts
mount -t tmpfs tmpfs /run
mount -t tmpfs tmpfs /tmp
mount -t debugfs debugfs /sys/kernel/debug 2>/dev/null || true

say "init starting: $(uname -r)"

i=0
while [ ! -b /dev/mmcblk0p38 ] && [ $i -lt 100 ]; do
	sleep 0.1
	i=$((i + 1))
done
if [ ! -b /dev/mmcblk0p38 ]; then
	say "mmcblk0p38 not found; sleeping before recovery"
	sleep 5
	reboot -f
fi

mount -t f2fs -o rw,noatime /dev/mmcblk0p38 /sdcard
if [ $? -ne 0 ]; then
	say "F2FS mount of mmcblk0p38 failed"
	sleep 5
	reboot -f
fi

IMG=/sdcard/media/0/asteroidos.ext4
if [ ! -f "$IMG" ]; then
	IMG=/sdcard/asteroidos.ext4
fi
if [ ! -f "$IMG" ]; then
	say "rootfs image not found (tried media/0 and root)"
	sleep 5
	reboot -f
fi
say "rootfs image: $IMG"

losetup /dev/loop0 "$IMG"
if [ $? -ne 0 ]; then
	say "losetup failed"
	sleep 5
	reboot -f
fi

mount -t ext4 -o rw,noatime,nodiratime /dev/loop0 /rootfs
if [ $? -ne 0 ]; then
	say "ext4 mount failed"
	sleep 5
	reboot -f
fi
say "rootfs mounted; switching soon"

# Keep userdata reachable from the new root for post-mortem logs.
mkdir -p /rootfs/mnt/sdcard
mount -o bind /sdcard /rootfs/mnt/sdcard 2>/dev/null || \
	mount --bind /sdcard /rootfs/mnt/sdcard 2>/dev/null || true

# Prepare pseudo filesystems inside the new root (same approach as the
# AsteroidOS reference initramfs: busybox switch_root tolerates these).
mkdir -p /rootfs/dev /rootfs/proc /rootfs/sys /rootfs/run /rootfs/tmp /rootfs/config
mount -t devtmpfs -o mode=0755,nr_inodes=0 devtmpfs /rootfs/dev
mkdir -p /rootfs/dev/pts /rootfs/dev/usb-ffs /rootfs/dev/usb-ffs/adb
mount -t devpts devpts /rootfs/dev/pts
mount -t tmpfs tmpfs /rootfs/run

# Persist early boot log inside the rootfs (ext4) before switch_root.
dmesg > /rootfs/tmp/k74-rootfs-pre.log 2>/dev/null || true

# Remove stale disarm flags from previous boots (rootfs /tmp persists on
# ext4, userdata /sdcard persists on F2FS).
rm -f /rootfs/tmp/adb_ok /tmp/adb_ok /sdcard/adb_ok

# Robust watchdog: static helper runs from the initramfs root (before
# switch_root, its root does not change).  It pre-opens /dev/mmcblk0p4 and
# /proc/sysrq-trigger, waits 120 s and then checks /sdcard/adb_ok (old-root
# view of userdata; from the booted rootfs the same file is
# /mnt/sdcard/adb_ok).  Without the flag it writes the BCB boot-recovery and
# reboots to TWRP using the reboot(2) syscall.
/wd 120 /sdcard/adb_ok &

# Drop the temporary debug mounts of the initramfs before switching root.
umount /sys/kernel/debug 2>/dev/null || true
umount /proc 2>/dev/null || true
umount /sys 2>/dev/null || true

exec switch_root /rootfs /lib/systemd/systemd
