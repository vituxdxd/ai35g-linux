[Português (BR)](../INSTALL-WINDOWS.md) | English

# Installing on Windows with PowerShell

This guide mirrors [INSTALL-TWRP.md](INSTALL-TWRP.md) for Windows 10/11 using PowerShell (5.1 or 7+). It assumes your Microwear ULTRA Ai 3 5G (`SC9832E/SL8541E`) already has TWRP installed and a working USB ADB driver.

Installation replaces only the `boot` partition (`p32`) and places `asteroidos.ext4` as a file inside `userdata` (`p38`). Keep the backup from Step 3 and you can restore stock Android anytime.

Do not follow this guide on a different watch model or board revision without verifying `/sys/class/block/mmcblk0p*/uevent` first.

## Prerequisites

Open PowerShell and install `adb` and `zstd` via `winget`:

```powershell
winget install --id Google.PlatformTools --exact --source winget
winget install --id Meta.Zstandard --exact --source winget
```

Restart PowerShell so the updated `PATH` loads, then verify both tools:

```powershell
adb version
zstd --version
```

If you do not have `winget` or `zstd` is not on your `PATH`, use one of these alternatives to extract `.zst` files:

- **7-Zip (GUI, simplest):** install version 24.01 or newer from [7-zip.org](https://www.7-zip.org/) (or `winget install --id 7zip.7zip --exact --source winget`). Right-click each `.zst` file and choose `7-Zip > Extract Here`.
- **Standalone `zstd.exe`:** download `zstd-vX.Y.Z-win64.zip` from [github.com/facebook/zstd/releases](https://github.com/facebook/zstd/releases), copy `zstd.exe` into `C:\ai35g`, and run `.\zstd.exe -d` instead of `zstd -d`.

If `adb` is also missing (no `winget`), download [Android SDK Platform-Tools for Windows](https://developer.android.com/tools/releases/platform-tools), extract it, and run `.\adb.exe` from that folder (or add it to `PATH`).

If `adb devices` does not list the watch, install the Google USB Driver or the Spreadtrum/UNISOC USB driver and verify there is no warning icon in Device Manager.

Download these three files from [Releases](https://github.com/vituxdxd/ai35g-linux/releases/latest) (`v2027.01.02-k7.4-v138`) into a simple folder such as `C:\ai35g`:

- `asteroid-boot.img.zst`
- `asteroidos.ext4.zst`
- `SHA256SUMS`

Switch into that folder:

```powershell
cd C:\ai35g
```

## Step 1: verify hashes and decompress

Validate all files against `SHA256SUMS`:

```powershell
Get-Content .\SHA256SUMS | ForEach-Object {
    if ($_ -match '^([0-9a-fA-F]{64})\s+\*?(.+)$') {
        $expected = $matches[1].ToLower()
        $file = $matches[2]
        $actual = (Get-FileHash -Path $file -Algorithm SHA256).Hash.ToLower()
        if ($actual -eq $expected) {
            "OK: $file"
        } else {
            throw "HASH MISMATCH: $file (expected $expected, got $actual)"
        }
    }
}
```

Once everything prints `OK`, decompress both images:

```powershell
zstd -d .\asteroid-boot.img.zst
zstd -d .\asteroidos.ext4.zst
```

Without `zstd` on `PATH`:
- With `zstd.exe` placed in `C:\ai35g`: run `.\zstd.exe -d .\asteroid-boot.img.zst` and `.\zstd.exe -d .\asteroidos.ext4.zst`.
- With **7-Zip 24.01+**: right-click each `.zst` archive, choose `7-Zip > Extract Here`, and confirm `asteroid-boot.img` (35 MiB) and `asteroidos.ext4` (1.25 GiB) are in the folder.

Stop and re-download if any hash fails.

## Step 2: reboot into TWRP

If the watch is not in TWRP yet, confirm `adb devices` shows it, verify `misc` is `mmcblk0p4`, write the 2048-byte `boot-recovery` BCB block, and reboot:

```powershell
adb shell 'grep ^PARTNAME= /sys/class/block/mmcblk0p4/uevent'
```

Make sure it prints `PARTNAME=misc`, then run:

```powershell
$bcb = New-Object byte[] 2048
$cmd = [System.Text.Encoding]::ASCII.GetBytes("boot-recovery`0")
[Array]::Copy($cmd, 0, $bcb, 0, $cmd.Length)
[System.IO.File]::WriteAllBytes("$PWD\misc-recovery.bin", $bcb)

adb push .\misc-recovery.bin /tmp/misc-recovery.bin
adb shell 'dd if=/tmp/misc-recovery.bin of=/dev/mmcblk0p4 bs=2048 count=1 && sync && rm -f /tmp/misc-recovery.bin'
adb reboot
```

Pass `-s <serial>` to each `adb` call if more than one Android device is attached. To clear a TWRP boot loop:

```powershell
adb shell 'dd if=/dev/zero of=/dev/mmcblk0p4 bs=2048 count=1 && sync'
adb reboot
```

If ADB is unavailable, you can alternatively write `misc-recovery.bin` to `misc` using `spd_dump` or SFD Tool with SL8541E/SC9832E `fdl1`/`fdl2` loaders.

## Step 3: back up stock boot

Inside TWRP, confirm the partition layout:

```powershell
adb shell 'grep ^PARTNAME= /sys/class/block/mmcblk0p32/uevent /sys/class/block/mmcblk0p31/uevent /sys/class/block/mmcblk0p4/uevent /sys/class/block/mmcblk0p38/uevent'
```

Expected: `boot` on `p32`, `pm_sys` on `p31`, `misc` on `p4`, and `userdata` on `p38`.

Do not use `adb shell "dd ..." > boot-android-backup.img` in PowerShell. PowerShell 5.1 writes `>` output as UTF-16 and `adb shell` can translate `\n` to `\r\n`, corrupting binary dumps. Write to `/tmp` on the watch and transfer with `adb pull`:

```powershell
adb shell 'dd if=/dev/mmcblk0p32 of=/tmp/boot-android-backup.img bs=1048576 && sync'
adb pull /tmp/boot-android-backup.img .\boot-android-backup.img
adb shell 'rm -f /tmp/boot-android-backup.img'
Get-FileHash .\boot-android-backup.img -Algorithm SHA256
```

Keep `boot-android-backup.img` somewhere safe. Never overwrite or erase `recovery`, `uboot`, `vbmeta`, `prodnv`, `l_fixnv1`, `l_fixnv2`, `pm_sys`, `logo`, or `fbootlogo`.

## Step 4: push rootfs and flash boot

`initramfs` checks `/sdcard/media/0/asteroidos.ext4` first and falls back to `/sdcard/asteroidos.ext4`. Push it as a file (do not flash it directly over `userdata`):

```powershell
adb shell 'mkdir -p /sdcard/media/0'
adb push .\asteroidos.ext4 /sdcard/media/0/asteroidos.ext4
```

Flash `asteroid-boot.img` to `mmcblk0p32`. Do not pass `conv=fsync` on TWRP's BusyBox (it rejects the flag); run `sync` and verify the SHA-256 readback:

```powershell
adb push .\asteroid-boot.img /tmp/asteroid-boot.img
adb shell 'dd if=/tmp/asteroid-boot.img of=/dev/mmcblk0p32 bs=1048576 && sync'
adb shell 'SIZE=$(stat -c%s /tmp/asteroid-boot.img); head -c "$SIZE" /dev/mmcblk0p32 2>/dev/null | sha256sum'
(Get-FileHash .\asteroid-boot.img -Algorithm SHA256).Hash.ToLower()
```

Both hashes must match. If BusyBox `head` rejects `-c`, compare the first 35 MiB via `dd`:

```powershell
adb shell 'dd if=/dev/mmcblk0p32 bs=1048576 count=35 2>/dev/null | sha256sum'
adb shell 'dd if=/tmp/asteroid-boot.img bs=1048576 count=35 2>/dev/null | sha256sum'
```

## Step 5: reboot (optional test watchdog)

Normal boots keep `/wd` disabled so the watch never auto-reboots to TWRP after sleeping. When testing a new kernel, arm the 120 s watchdog before rebooting:

```powershell
adb shell 'dd if=/dev/zero of=/dev/mmcblk0p4 bs=2048 count=1 && sync'
adb shell 'touch /sdcard/.ai35g-test-boot && rm -f /sdcard/adb_ok && sync'
adb reboot
```

Once `adb devices` lists the watch (17-25 s), disarm the watchdog and remove the test flag:

```powershell
adb shell 'touch /mnt/sdcard/adb_ok && rm -f /mnt/sdcard/.ai35g-test-boot && sync'
```

Without the watchdog, clear the BCB (`dd if=/dev/zero of=/dev/mmcblk0p4 bs=2048 count=1 && sync`) and run `adb reboot`.

## First boot

On first boot, the system automatically extracts `wcnmodem.bin`, `gpsgl.bin`, and `gpsbd.bin` from the watch's own partitions into `/lib/firmware/`, and loads `pm_sys` directly from `mmcblk0p31` on every boot.

`ai35g-tuning.service` sets `schedutil/rate_limit_us=20000`, binds `power_allocator` on thermal zones, and enables 512 MiB LZ4 `zram0`.

Quick checks:

```powershell
adb shell 'ls -lh /lib/firmware/wcnmodem.bin /lib/firmware/gpsgl.bin /lib/firmware/gpsbd.bin'
adb shell 'cat /sys/power/mem_sleep'
```

`mem_sleep` should print `s2idle [deep]`.

Connect Wi-Fi with ConnMan:

```powershell
adb shell 'connmanctl enable wifi && connmanctl scan wifi && connmanctl services'
adb shell 'connmanctl agent on && connmanctl connect <wifi_service>'
```

Skip the first-run wizard straight to the watchface:

```powershell
adb shell 'su -s /bin/sh ceres -c "XDG_RUNTIME_DIR=/run/user/1000 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/1000/bus dconf write /org/asteroidos/launcher/firstRunDone true"'
adb shell 'su -s /bin/sh ceres -c "XDG_RUNTIME_DIR=/run/user/1000 systemctl --user restart asteroid-launcher.service"'
```

Set the clock manually if offline:

```powershell
adb shell 'date -s "2026-12-30 12:00:00" && hwclock -u -w && echo 0 > /var/cache/swclock-offset/offset-storage'
```

## Manual firmware extraction and placement (optional)

Use this section only if you want a separate backup of the four proprietary UNISOC binaries (`wcnmodem.bin`, `gpsgl.bin`, `gpsbd.bin`, and `pm_sys`) or need to place them manually. Never publish these files to public repos.

Verify partition names:

```powershell
adb shell 'grep ^PARTNAME= /sys/class/block/mmcblk0p23/uevent /sys/class/block/mmcblk0p24/uevent /sys/class/block/mmcblk0p25/uevent /sys/class/block/mmcblk0p31/uevent'
```

Expected: `p23`=`gpsgl`, `p24`=`gpsbd`, `p25`=`wcnmodem`, `p31`=`pm_sys`.

Dump to `/tmp` on the watch and pull with `adb pull` (do not redirect `>` in PowerShell):

```powershell
New-Item -ItemType Directory -Force .\firmwares-ai35g | Out-Null

adb shell 'dd if=/dev/mmcblk0p25 of=/tmp/wcnmodem.bin bs=1024 count=1504 && dd if=/dev/mmcblk0p23 of=/tmp/gpsgl.bin bs=1024 count=600 && dd if=/dev/mmcblk0p24 of=/tmp/gpsbd.bin bs=1024 count=600 && dd if=/dev/mmcblk0p31 of=/tmp/pm_sys.img bs=1048576 && sync'

adb pull /tmp/wcnmodem.bin .\firmwares-ai35g\wcnmodem.bin
adb pull /tmp/gpsgl.bin    .\firmwares-ai35g\gpsgl.bin
adb pull /tmp/gpsbd.bin    .\firmwares-ai35g\gpsbd.bin
adb pull /tmp/pm_sys.img   .\firmwares-ai35g\pm_sys.img

adb shell 'rm -f /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin /tmp/pm_sys.img'
Get-ChildItem .\firmwares-ai35g | Select-Object Name, Length
```

Expected sizes are `1540096` (`wcnmodem.bin`), `614400` (`gpsgl.bin` and `gpsbd.bin`), and `1048576` (`pm_sys.img`).

Trim `pm_sys` before its `AVB0` footer using PowerShell (no Python required):

```powershell
$raw = [System.IO.File]::ReadAllBytes("$PWD\firmwares-ai35g\pm_sys.img")
$avbOff = -1
for ($i = 0x4000; $i -le 0xEC00 - 4; $i++) {
    if ($raw[$i] -eq 0x41 -and $raw[$i+1] -eq 0x56 -and $raw[$i+2] -eq 0x42 -and $raw[$i+3] -eq 0x30) {
        $avbOff = $i
        break
    }
}
if ($avbOff -lt 0) { throw "AVB0 footer not found" }
$sp = [BitConverter]::ToUInt32($raw, 0)
$reset = [BitConverter]::ToUInt32($raw, 4)
if ($sp -lt 0x100 -or $sp -gt 0x10000 -or ($reset -band 1) -eq 0 -or $reset -ge $avbOff) {
    throw ("Invalid vector table: sp=0x{0:X} reset=0x{1:X}" -f $sp, $reset)
}
$fw = New-Object byte[] $avbOff
[Array]::Copy($raw, 0, $fw, 0, $avbOff)
[System.IO.File]::WriteAllBytes("$PWD\firmwares-ai35g\pm_sys", $fw)
"extracted pm_sys: $avbOff bytes (sp=0x{0:X}, reset=0x{1:X})" -f $sp, $reset
```

Place `wcnmodem.bin`, `gpsgl.bin`, and `gpsbd.bin` with AsteroidOS running:

```powershell
adb push .\firmwares-ai35g\wcnmodem.bin /tmp/wcnmodem.bin
adb push .\firmwares-ai35g\gpsgl.bin    /tmp/gpsgl.bin
adb push .\firmwares-ai35g\gpsbd.bin    /tmp/gpsbd.bin
adb shell 'mkdir -p /lib/firmware && cp /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin /lib/firmware/ && chmod 0644 /lib/firmware/wcnmodem.bin /lib/firmware/gpsgl.bin /lib/firmware/gpsbd.bin && chown root:root /lib/firmware/wcnmodem.bin /lib/firmware/gpsgl.bin /lib/firmware/gpsbd.bin && rm -f /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin && sync'
adb shell 'systemctl restart ai35g-wcn-init.service'
```

Or stage them inside `asteroidos.ext4` from TWRP:

```powershell
adb push .\firmwares-ai35g\wcnmodem.bin /tmp/wcnmodem.bin
adb push .\firmwares-ai35g\gpsgl.bin    /tmp/gpsgl.bin
adb push .\firmwares-ai35g\gpsbd.bin    /tmp/gpsbd.bin
adb shell 'mknod /dev/block/loop0 b 7 0 2>/dev/null || true; losetup /dev/block/loop0 /sdcard/media/0/asteroidos.ext4; mkdir -p /tmp/ast; mount -o rw /dev/block/loop0 /tmp/ast; mkdir -p /tmp/ast/lib/firmware; cp /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin /tmp/ast/lib/firmware/; chmod 0644 /tmp/ast/lib/firmware/wcnmodem.bin /tmp/ast/lib/firmware/gpsgl.bin /tmp/ast/lib/firmware/gpsbd.bin; chown 0:0 /tmp/ast/lib/firmware/wcnmodem.bin /tmp/ast/lib/firmware/gpsgl.bin /tmp/ast/lib/firmware/gpsbd.bin; rm -f /tmp/wcnmodem.bin /tmp/gpsgl.bin /tmp/gpsbd.bin; sync; umount /tmp/ast; losetup -d /dev/block/loop0 2>/dev/null || true'
```

Do not put `pm_sys` into `/lib/firmware/` or inside `asteroidos.ext4`. Never flash the trimmed `pm_sys` file back onto `mmcblk0p31` (dropping `AVB0` can break boot); only restore the full 1 MiB `pm_sys.img`.

## Rolling back to Android

Boot into TWRP and restore your `boot` backup:

```powershell
adb push .\boot-android-backup.img /tmp/boot-android-backup.img
adb shell 'dd if=/tmp/boot-android-backup.img of=/dev/mmcblk0p32 bs=1048576 && sync'
adb shell 'rm -f /sdcard/media/0/asteroidos.ext4 /sdcard/adb_ok /tmp/boot-android-backup.img && sync'
adb reboot
```
