#!/bin/sh
# Confirms a successful update boot so the initramfs 120 s watchdog disarms.
# Runs only after graphical.target is reached; if boot hangs earlier the
# initramfs watchdog writes boot-recovery and falls back to TWRP.
if [ ! -f /mnt/sdcard/.ai35g-test-boot ]; then
    exit 0
fi
sleep 20
if [ -f /mnt/sdcard/.ai35g-test-boot ]; then
    touch /mnt/sdcard/adb_ok
    sync
    rm -f /mnt/sdcard/.ai35g-test-boot
    echo "ai35g: update boot confirmed, watchdog disarmed" > /dev/kmsg 2>/dev/null || true
fi
exit 0
