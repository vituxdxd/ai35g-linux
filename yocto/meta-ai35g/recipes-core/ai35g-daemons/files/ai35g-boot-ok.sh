#!/bin/sh
# Confirms a successful update boot so the initramfs 120 s watchdog disarms.
# Waits for the Wayland compositor to be alive after multi-user.target; if boot
# hangs or the compositor never comes up, the 120 s initramfs watchdog writes
# boot-recovery to misc and falls back to TWRP.
if [ -f /run/ai35g-reload-sshd ]; then
    rm -f /run/ai35g-reload-sshd
    systemctl daemon-reload || true
    if systemctl is-enabled -q sshd.socket 2>/dev/null; then
        systemctl restart sshd.socket || true
    else
        systemctl stop sshd.socket || true
    fi
fi
if [ ! -f /mnt/sdcard/.ai35g-test-boot ] && [ ! -f /mnt/sdcard/media/0/.ai35g-updater/pending.json ]; then
    exit 0
fi
set -e

# Wait up to 40 s for the compositor socket and launcher process.
i=0
while [ $i -lt 40 ]; do
    if [ -S /run/user/1000/wayland-0 ] && (pidof asteroid-launcher >/dev/null 2>&1 || pidof launcher >/dev/null 2>&1); then
        break
    fi
    sleep 1
    i=$((i + 1))
done
if [ ! -S /run/user/1000/wayland-0 ] || ! (pidof asteroid-launcher >/dev/null 2>&1 || pidof launcher >/dev/null 2>&1); then
    echo "ai35g: compositor not ready; keeping watchdog armed" > /dev/kmsg 2>/dev/null || true
    exit 1
fi

# Give the UI 10 s to make sure it stays up cleanly before confirming.
sleep 10
if ! (pidof asteroid-launcher >/dev/null 2>&1 || pidof launcher >/dev/null 2>&1); then
    echo "ai35g: compositor exited during grace period; keeping watchdog armed" > /dev/kmsg 2>/dev/null || true
    exit 1
fi

confirmed=0
if [ -f /mnt/sdcard/media/0/.ai35g-updater/pending.json ]; then
    /usr/bin/ai35g-updaterd --confirm-boot
    confirmed=1
fi
if [ -f /mnt/sdcard/.ai35g-test-boot ]; then
    touch /mnt/sdcard/adb_ok
    sync
    rm -f /mnt/sdcard/.ai35g-test-boot
fi
if [ "$confirmed" = 1 ]; then
    systemctl restart ai35g-updaterd.service || true
fi
echo "ai35g: update boot confirmed, watchdog disarmed" > /dev/kmsg 2>/dev/null || true
exit 0
