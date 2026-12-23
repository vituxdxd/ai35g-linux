#!/bin/sh
set -u
exec >> /var/log/ai35g-usb-adb.log 2>&1
echo "=== ai35g-usb-adb start $(date) ==="

mkdir -p /config
mountpoint -q /config || mount -t configfs none /config

for u in /config/usb_gadget/*/UDC; do
    [ -e "$u" ] || continue
    echo "" > "$u" 2>/dev/null || true
done

G=/config/usb_gadget/g1
mkdir -p "$G" "$G/strings/0x409" "$G/configs/b.1/strings/0x409" "$G/functions/ffs.adb"
echo 0x18d1 > "$G/idVendor"
echo 0xd002 > "$G/idProduct"
echo 0x0200 > "$G/bcdUSB"
SERIAL=$(sed -n 's/.*androidboot.serialno=\([^ ]*\).*/\1/p' /proc/cmdline)
[ -n "$SERIAL" ] || SERIAL="0123456789abcdef"
echo "$SERIAL" > "$G/strings/0x409/serialnumber"
echo "AsteroidOS" > "$G/strings/0x409/manufacturer"
echo "ULTRA-Ai3-5G" > "$G/strings/0x409/product"
echo "adb" > "$G/configs/b.1/strings/0x409/configuration"
echo 500 > "$G/configs/b.1/MaxPower"
ln -sf "$G/functions/ffs.adb" "$G/configs/b.1/f1"

mkdir -p /dev/usb-ffs/adb
mountpoint -q /dev/usb-ffs/adb || mount -t functionfs adb /dev/usb-ffs/adb

/usr/bin/adbd &
ADBD_PID=$!

# Wait for adbd to write FunctionFS descriptors to ep0 (creates ep1/ep2)
i=0
while [ ! -e /dev/usb-ffs/adb/ep1 ] && [ $i -lt 50 ]; do
    sleep 0.1
    i=$((i + 1))
done
echo "ep1 ready check: $(ls /dev/usb-ffs/adb/ 2>&1)"

UDC=$(ls /sys/class/udc | head -n 1)
echo "Binding UDC=$UDC"
echo "$UDC" > "$G/UDC"
echo "UDC now: $(cat "$G/UDC")"

wait "$ADBD_PID"
