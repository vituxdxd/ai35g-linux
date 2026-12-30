[Português (BR)](../INSTALL-TWRP.md) | English

# Installing with TWRP

This guide assumes your Microwear ULTRA Ai 3 5G (`SC9832E/SL8541E`) already has TWRP installed and working `adb` access. For Windows PowerShell, use [INSTALL-WINDOWS.md](INSTALL-WINDOWS.md). Installation replaces only the `boot` partition (`p32`) and places `asteroidos.ext4` inside `userdata` (`p38`). Keep the backup from Step 3 and you can return to stock Android anytime.

## Prerequisites

Install `adb`, `zstd`, and `sha256sum` on your computer. The three expected installation artifacts are:

- `asteroid-boot.img.zst`
- `asteroidos.ext4.zst`
- `SHA256SUMS`

Download all three files from [Releases](https://github.com/vituxdxd/ai35g-linux/releases/latest) (`v2026.12.30-k7.4-v138`). If you prefer to build from source, use `patches/` and [yocto/README.md](../../yocto/README.md), then pack the boot image with `scripts/pack_k74.py`.

Do not follow this guide on a different watch model or board revision without verifying `/sys/class/block/mmcblk0p*/uevent` first.

## Why proprietary firmwares are not in the repo

Wi-Fi, Bluetooth, GPS, and the Cortex-M4 power coprocessor depend on proprietary UNISOC binaries (`wcnmodem.bin`, `gpsgl.bin`, `gpsbd.bin`, and `pm_sys`). They stay out of git and release assets because of copyright restrictions and batch-specific calibration differences.

You do not need to extract them by hand during a normal install:

- On first boot, `ai35g-extract-fw.service` runs `scripts/ai35g-extract-fw.sh`, reads three eMMC partitions read-only, and writes them to `/lib/firmware/`:
  - `/dev/mmcblk0p25` -> `wcnmodem.bin` (1504 KiB)
  - `/dev/mmcblk0p23` -> `gpsgl.bin` (600 KiB)
  - `/dev/mmcblk0p24` -> `gpsbd.bin` (600 KiB)
- On every boot, `ai35g-pmsys-load.service` runs `ai35g-pmsys-load.py` (after `ai35g-wcn-init.service`), reads `pm_sys` directly from `/dev/disk/by-partlabel/pm_sys` (`mmcblk0p31`) before the `AVB0` footer, and loads it into CM4 IRAM at `0x50800000`. It sets `AON_EB1 BIT(22)` and `AON_EB2 BIT(14)` (confirmed on cold boot) and switches `/sys/power/mem_sleep` to `deep` only after the CM4 reports ready (`cm4_sts & 2` and `sp_dslp_ena & 1`).

`ai35g-extract-fw.sh` never modifies source partitions and skips files that already exist under `/lib/firmware/`. If you want to extract and place them yourself (for backups or custom images), see [Manual firmware extraction and placement (optional)](#manual-firmware-extraction-and-placement-optional) below.

## Step 1: verify and decompress

In the folder containing the release (or built) files:

```sh
sha256sum -c SHA256SUMS
zstd -d asteroid-boot.img.zst
zstd -d asteroidos.ext4.zst
```

If any SHA-256 check fails, stop and re-download or rebuild before flashing.

## Step 2: reboot into TWRP

With the watch running Android (or an older AsteroidOS build) over USB:

```sh
./scripts/force-twrp.sh
```

The script checks that `/dev/mmcblk0p4` is `misc`, writes `boot-recovery` into the BCB block, and reboots into recovery. Pass `--serial <id>` if more than one Android device is attached.

If ADB is unavailable, generate a 2048-byte `misc-recovery.bin` and print the `spd_dump` command:

```sh
./scripts/force-twrp.sh --mode spd --fdl1 /path/to/fdl1.bin --fdl2 /path/to/fdl2.bin
```

To break out of a TWRP boot loop, clear the BCB:

```sh
./scripts/force-twrp.sh --clear
```

## Step 3: back up stock boot

Inside TWRP, verify the partition layout (`boot` on `p32`, `pm_sys` on `p31`, `misc` on `p4`, `userdata` on `p38`) and dump `boot` to your host:

```sh
adb shell 'grep ^PARTNAME= /sys/class/block/mmcblk0p32/uevent /sys/class/block/mmcblk0p31/uevent /sys/class/block/mmcblk0p4/uevent /sys/class/block/mmcblk0p38/uevent'
adb shell 'dd if=/dev/mmcblk0p32 bs=1048576 2>/dev/null' > boot-android-backup.img
sha256sum boot-android-backup.img
```

Store `boot-android-backup.img` somewhere safe. Never overwrite or erase `recovery`, `uboot`, `vbmeta`, `prodnv`, `l_fixnv`, `pm_sys`, `logo`, or `fbootlogo`.

## Step 4: push rootfs and flash boot

`initramfs` checks `/sdcard/media/0/asteroidos.ext4` first and falls back to `/sdcard/asteroidos.ext4`:

```sh
adb shell 'mkdir -p /sdcard/media/0'
adb push asteroidos.ext4 /sdcard/media/0/asteroidos.ext4
```

Flash `asteroid-boot.img` to `mmcblk0p32`. Do not pass `conv=fsync` on TWRP's BusyBox (it rejects the flag); run `sync` instead and read back the SHA-256 hash:

```sh
adb push asteroid-boot.img /tmp/asteroid-boot.img
adb shell 'dd if=/tmp/asteroid-boot.img of=/dev/mmcblk0p32 bs=1048576 && sync'
adb shell 'SIZE=$(stat -c%s /tmp/asteroid-boot.img); head -c "$SIZE" /dev/mmcblk0p32 2>/dev/null | sha256sum'
sha256sum asteroid-boot.img
```

If BusyBox `head` rejects `-c`, compare the first 35 MiB with `dd`:

```sh
adb shell 'dd if=/dev/mmcblk0p32 bs=1048576 count=35 2>/dev/null | sha256sum'
adb shell 'dd if=/tmp/asteroid-boot.img bs=1048576 count=35 2>/dev/null | sha256sum'
```

Note: if you ever copy binaries or systemd units manually inside TWRP, BusyBox lacks `install`; use `cp` and `chmod`.

## Step 5: reboot (optional test watchdog)

During normal boots, `initramfs` disables `/wd` so the watch does not reboot into TWRP after sleeping. When testing a new kernel with a safety net, arm the 120 s `/wd` by creating `/sdcard/.ai35g-test-boot`:

```sh
./scripts/force-twrp.sh --clear --no-reboot
adb shell 'touch /sdcard/.ai35g-test-boot && rm -f /sdcard/adb_ok && sync'
adb reboot
```

Once `adb devices` shows the watch (about 17-25 s), disarm the watchdog and remove the flag:

```sh
adb shell 'touch /mnt/sdcard/adb_ok && rm -f /mnt/sdcard/.ai35g-test-boot && sync'
```

Without `.ai35g-test-boot`, just run `./scripts/force-twrp.sh --clear --no-reboot && adb reboot`.

## First boot

- `ai35g-extract-fw.service` copies `wcnmodem.bin`, `gpsgl.bin`, and `gpsbd.bin` into `/lib/firmware/` (under a second, runs once). Verify with `ls -lh /lib/firmware/wcnmodem.bin /lib/firmware/gpsgl.bin /lib/firmware/gpsbd.bin`.
- `ai35g-tuning.service` sets `schedutil/rate_limit_us=20000`, ensures `power_allocator` on thermal zones, and activates 512 MiB LZ4 `zram0`.
- AsteroidOS starts its first-run wizard (language, timezone, time, date). To jump straight to the watchface over `adb`:

```sh
adb shell 'su -s /bin/sh ceres -c "XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus dconf write /org/asteroidos/launcher/firstRunDone true"'
adb shell 'su -s /bin/sh ceres -c "XDG_RUNTIME_DIR=/run/user/1000 systemctl --user restart asteroid-launcher.service"'
```

Time sync uses `pool.ntp.org` via `systemd-timesyncd` and ConnMan. If offline, set the clock manually and write UTC to the RTC:

```sh
adb shell 'date -s "2026-12-29 20:00:00" && hwclock -u -w && echo 0 > /var/cache/swclock-offset/offset-storage'
```

## Wi-Fi, AOD, and hardware video

Connect Wi-Fi with ConnMan (credentials stay strictly inside `/var/lib/connman/` on the watch):

```sh
adb shell 'connmanctl enable wifi && connmanctl scan wifi && connmanctl services'
adb shell 'connmanctl agent on && connmanctl connect <wifi_service>'
```

Always-On Display (AOD) scheduling lives under Settings -> Display so you can keep AOD active only during a chosen window (for example, at night).

For hardware-decoded H.264 video (VSP V4L2), run `mpv --profile=fast --vo=gpu --gpu-context=wayland --hwdec=v4l2m2m-copy --ao=pulse` (smooth up to 720p).

## Manual firmware extraction and placement (optional)

For a standard install you can skip this section because the OS handles extraction and loading automatically. Use these steps if you want a separate backup of the four binaries, are building your own `asteroidos.ext4`, or need to place the files manually.

Never publish these files to GitHub or public forums: they are proprietary UNISOC binaries.

### 1. Verify the partition mapping

Confirm the block numbers match your watch before reading anything:

```sh
adb shell 'grep ^PARTNAME= /sys/class/block/mmcblk0p23/uevent /sys/class/block/mmcblk0p24/uevent /sys/class/block/mmcblk0p25/uevent /sys/class/block/mmcblk0p31/uevent'
```

Expected output:
- `mmcblk0p23`: `gpsgl`
- `mmcblk0p24`: `gpsbd`
- `mmcblk0p25`: `wcnmodem`
- `mmcblk0p31`: `pm_sys`

Adjust the commands below if any partition number differs.

### 2. Extract the files to your computer

With `adb` connected (works from either TWRP or AsteroidOS), dump each partition read-only into a local folder:

```sh
mkdir -p firmwares-ai35g
adb shell 'dd if=/dev/mmcblk0p25 bs=1024 count=1504 2>/dev/null' > firmwares-ai35g/wcnmodem.bin
adb shell 'dd if=/dev/mmcblk0p23 bs=1024 count=600 2>/dev/null'  > firmwares-ai35g/gpsgl.bin
adb shell 'dd if=/dev/mmcblk0p24 bs=1024 count=600 2>/dev/null'  > firmwares-ai35g/gpsbd.bin
adb shell 'dd if=/dev/mmcblk0p31 bs=1048576 2>/dev/null'       > firmwares-ai35g/pm_sys.img
ls -lh firmwares-ai35g/
```

Expected byte sizes are `1540096` (`wcnmodem.bin`), `614400` (`gpsgl.bin` and `gpsbd.bin`), and `1048576` (`pm_sys.img`).

`pm_sys.img` holds the full partition including its trailing AVB footer. To extract just the Cortex-M4 image (the same trim `ai35g-pmsys-load.py` performs before copying into IRAM at `0x50800000`), run this on your host:

```sh
python3 - <<'PY'
import pathlib, struct

raw = pathlib.Path("firmwares-ai35g/pm_sys.img").read_bytes()
avb_off = raw.find(b"AVB0", 0x4000, 0xEC00)
assert avb_off > 0, "AVB0 footer not found"
fw = raw[:avb_off]
sp, reset = struct.unpack_from("<II", fw, 0)
assert 0x100 <= sp <= 0x10000 and (reset & 1) and reset < avb_off, (hex(sp), hex(reset))
pathlib.Path("firmwares-ai35g/pm_sys").write_bytes(fw)
print(f"extracted pm_sys: {len(fw)} bytes (sp={sp:#x}, reset={reset:#x})")
PY
```

### 3. Where each file goes

**`wcnmodem.bin`, `gpsgl.bin`, and `gpsbd.bin`** go under `/lib/firmware/` inside AsteroidOS, mode `0644`, owned by `root:root`.

Option A, from a booted AsteroidOS system (simplest):

```sh
adb push firmwares-ai35g/wcnmodem.bin /tmp/wcnmodem.bin
adb push firmwares-ai35g/gpsgl.bin /tmp/gpsgl.bin
adb push firmwares-ai35g/gpsbd.bin /tmp/gpsbd.bin
adb shell 'mkdir -p /lib/firmware && cp /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin /lib/firmware/ && chmod 0644 /lib/firmware/wcnmodem.bin /lib/firmware/gpsgl.bin /lib/firmware/gpsbd.bin && chown root:root /lib/firmware/wcnmodem.bin /lib/firmware/gpsgl.bin /lib/firmware/gpsbd.bin && rm -f /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin && sync'
adb shell 'systemctl restart ai35g-wcn-init.service'
```

Option B, from TWRP (before first boot or while staging `asteroidos.ext4`):

```sh
adb push firmwares-ai35g/wcnmodem.bin /tmp/wcnmodem.bin
adb push firmwares-ai35g/gpsgl.bin /tmp/gpsgl.bin
adb push firmwares-ai35g/gpsbd.bin /tmp/gpsbd.bin
adb shell '
mknod /dev/block/loop0 b 7 0 2>/dev/null || true
losetup /dev/block/loop0 /sdcard/media/0/asteroidos.ext4
mkdir -p /tmp/ast
mount -o rw /dev/block/loop0 /tmp/ast
mkdir -p /tmp/ast/lib/firmware
cp /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin /tmp/ast/lib/firmware/
chmod 0644 /tmp/ast/lib/firmware/wcnmodem.bin /tmp/ast/lib/firmware/gpsgl.bin /tmp/ast/lib/firmware/gpsbd.bin
chown 0:0 /tmp/ast/lib/firmware/wcnmodem.bin /tmp/ast/lib/firmware/gpsgl.bin /tmp/ast/lib/firmware/gpsbd.bin
rm -f /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin
sync
umount /tmp/ast
losetup -d /dev/block/loop0 2>/dev/null || true
'
```

If you prefer re-running the automatic extractor inside AsteroidOS, execute `sh /usr/bin/ai35g-extract-fw.sh` (or `systemctl restart ai35g-extract-fw.service`).

**`pm_sys`** does not belong in `/lib/firmware/` or inside `asteroidos.ext4`. `ai35g-pmsys-load.service` reads it directly from `/dev/disk/by-partlabel/pm_sys` (`mmcblk0p31`) on every boot. Never write the trimmed `pm_sys` file back to `mmcblk0p31` (that drops the `AVB0` footer and can break boot); only ever restore the full 1 MiB `pm_sys.img`.

### 4. Verify the result

With AsteroidOS running:

```sh
adb shell 'ls -lh /lib/firmware/wcnmodem.bin /lib/firmware/gpsgl.bin /lib/firmware/gpsbd.bin'
adb shell 'journalctl -u ai35g-extract-fw.service -u ai35g-wcn-init.service -u ai35g-pmsys-load.service --no-pager -n 40'
adb shell 'cat /sys/power/mem_sleep'
```

`mem_sleep` should print `s2idle [deep]` (with `[deep]` active), and `ls -lh` should list all three files in `/lib/firmware/`.

## Rolling back to Android

Boot into TWRP (`./scripts/force-twrp.sh`) and restore your `boot` backup:

```sh
adb push boot-android-backup.img /tmp/boot-android-backup.img
adb shell 'dd if=/tmp/boot-android-backup.img of=/dev/mmcblk0p32 bs=1048576 && sync'
adb shell 'rm -f /sdcard/media/0/asteroidos.ext4 /sdcard/adb_ok && sync'
adb reboot
```
