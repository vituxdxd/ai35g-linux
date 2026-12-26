#!/bin/sh
# Extracts proprietary UNISOC WCN/GNSS firmwares from the watch's own eMMC
# partitions into /lib/firmware/ on first boot. Read-only on source partitions.
set -eu

FWDIR=/lib/firmware
mkdir -p "$FWDIR"

extract_if_missing() {
    part="$1"
    out="$2"
    count_kb="$3"
    if [ -s "$FWDIR/$out" ]; then
        return 0
    fi
    if [ ! -b "$part" ]; then
        echo "ai35g-extract-fw: missing $part for $out" >&2
        return 0
    fi
    tmp="$FWDIR/.${out}.tmp"
    dd if="$part" of="$tmp" bs=1024 count="$count_kb" 2>/dev/null
    sync
    mv "$tmp" "$FWDIR/$out"
    chmod 0644 "$FWDIR/$out"
    echo "ai35g-extract-fw: extracted $out (${count_kb} KiB) from $part"
}

# mmcblk0p25 = wcnmodem (Wi-Fi/BT, max 0x178000 = 1504 KiB)
extract_if_missing /dev/mmcblk0p25 wcnmodem.bin 1504
# mmcblk0p23 = gpsgl (GPS+GLONASS, 600 KiB)
extract_if_missing /dev/mmcblk0p23 gpsgl.bin 600
# mmcblk0p24 = gpsbd (GPS+BeiDou, 600 KiB)
extract_if_missing /dev/mmcblk0p24 gpsbd.bin 600
