#!/usr/bin/env bash
# Forces the Microwear ULTRA Ai 3 5G (SC9832E/SL8541E) to boot into TWRP
# on the next restart by writing "boot-recovery" to the misc BCB partition
# (/dev/mmcblk0p4). Zero binary blobs are needed; the BCB is generated on the fly.
#
# Usage:
#   ./scripts/force-twrp.sh                  # via adb (auto-selects single device)
#   ./scripts/force-twrp.sh --serial <id>    # via adb with explicit serial
#   ./scripts/force-twrp.sh --no-reboot      # write BCB without rebooting yet
#   ./scripts/force-twrp.sh --clear          # zero the BCB command block (exit TWRP loop)
#   ./scripts/force-twrp.sh --mode spd       # generate misc-recovery.bin and print spd_dump command
#   ./scripts/force-twrp.sh --mode spd --exec --fdl1 <path> --fdl2 <path>
set -euo pipefail

MODE="adb"
SERIAL=""
DO_REBOOT=1
CLEAR=0
EXEC_SPD=0
SPD_DUMP="spd_dump"
FDL1=""
FDL2=""
OUT_BIN="./misc-recovery.bin"

usage() {
    sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --mode) MODE="${2:?}"; shift 2 ;;
        --serial|-s) SERIAL="${2:?}"; shift 2 ;;
        --no-reboot) DO_REBOOT=0; shift ;;
        --clear) CLEAR=1; shift ;;
        --exec) EXEC_SPD=1; shift ;;
        --spd-dump) SPD_DUMP="${2:?}"; shift 2 ;;
        --fdl1) FDL1="${2:?}"; shift 2 ;;
        --fdl2) FDL2="${2:?}"; shift 2 ;;
        --out) OUT_BIN="${2:?}"; shift 2 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "Erro: opcao desconhecida: $1" >&2; usage >&2; exit 2 ;;
    esac
done

make_bcb_file() {
    local target="$1"
    python3 - "$target" "$CLEAR" <<'PY'
import sys
from pathlib import Path

out = Path(sys.argv[1])
clear = sys.argv[2] == "1"
buf = bytearray(2048)
if not clear:
    cmd = b"boot-recovery\x00"
    buf[:len(cmd)] = cmd
out.write_bytes(buf)
PY
}

if [[ "$MODE" == "spd" ]]; then
    make_bcb_file "$OUT_BIN"
    if [[ "$CLEAR" == "1" ]]; then
        echo "Gerado BCB zerado em: $OUT_BIN (2048 bytes)"
    else
        echo "Gerado BCB boot-recovery em: $OUT_BIN (2048 bytes)"
    fi

    FDL1_ARG="${FDL1:-<caminho-fdl1.bin>}"
    FDL2_ARG="${FDL2:-<caminho-fdl2.bin>}"
    CMD=("$SPD_DUMP" exec_addr 0x65015f08 fdl "$FDL1_ARG" 0x5000 fdl "$FDL2_ARG" 0x9efffe00 exec w misc "$OUT_BIN" reset)
    echo "Comando spd_dump:"
    printf '  %q' "${CMD[@]}"
    echo

    if [[ "$EXEC_SPD" == "1" ]]; then
        if [[ -z "$FDL1" || -z "$FDL2" ]]; then
            echo "Erro: --exec exige --fdl1 e --fdl2." >&2
            exit 2
        fi
        exec "${CMD[@]}"
    fi
    exit 0
fi

if [[ "$MODE" != "adb" ]]; then
    echo "Erro: --mode invalido ($MODE). Use 'adb' ou 'spd'." >&2
    exit 2
fi

ADB=(adb)
if [[ -n "$SERIAL" ]]; then
    ADB+=(-s "$SERIAL")
fi

# Verify a single reachable adb device and root access on misc partition.
STATE="$("${ADB[@]}" get-state 2>/dev/null || true)"
if [[ "$STATE" != "device" && "$STATE" != "recovery" ]]; then
    echo "Erro: dispositivo nao encontrado via adb (estado='$STATE')." >&2
    echo "Se o relogio nao sobe ADB, use --mode spd." >&2
    exit 1
fi

TMP_LOCAL="$(mktemp -t ai35g-bcb.XXXXXX)"
trap 'rm -f "$TMP_LOCAL"' EXIT
make_bcb_file "$TMP_LOCAL"

REMOTE_TMP="/tmp/ai35g-bcb.bin"
"${ADB[@]}" push "$TMP_LOCAL" "$REMOTE_TMP" >/dev/null

# Verify /dev/mmcblk0p4 really is the misc partition before writing.
VERIFY_CMD='
set -e
if [ -b /dev/mmcblk0p4 ]; then
    PART=/dev/mmcblk0p4
    SYSNODE=/sys/class/block/mmcblk0p4/uevent
elif [ -b /dev/block/mmcblk0p4 ]; then
    PART=/dev/block/mmcblk0p4
    SYSNODE=/sys/class/block/mmcblk0p4/uevent
else
    echo "Erro: mmcblk0p4 nao existe (nem em /dev nem em /dev/block)." >&2
    exit 1
fi
if [ -r "$SYSNODE" ]; then
    NAME=$(sed -n "s/^PARTNAME=//p" "$SYSNODE")
    if [ -n "$NAME" ] && [ "$NAME" != "misc" ]; then
        echo "Erro: mmcblk0p4 nao parece ser misc (PARTNAME=$NAME)." >&2
        exit 1
    fi
fi
dd if='"$REMOTE_TMP"' of="$PART" bs=2048 count=1 2>/dev/null
sync
CHECK=$(dd if="$PART" bs=1 count=13 2>/dev/null | tr -d "\0")
rm -f '"$REMOTE_TMP"'
echo "BCB_COMMAND=${CHECK:-<vazio>}"
'

OUT="$("${ADB[@]}" shell "$VERIFY_CMD")"
echo "$OUT"

if [[ "$CLEAR" == "1" ]]; then
    if ! grep -q "BCB_COMMAND=<vazio>" <<<"$OUT"; then
        echo "Erro: falha ao confirmar limpeza do BCB." >&2
        exit 1
    fi
else
    if ! grep -q "BCB_COMMAND=boot-recovery" <<<"$OUT"; then
        echo "Erro: falha ao confirmar escrita de boot-recovery no BCB." >&2
        exit 1
    fi
fi

if [[ "$DO_REBOOT" == "1" ]]; then
    echo "Reiniciando o relogio..."
    "${ADB[@]}" reboot || "${ADB[@]}" shell "sync && reboot -f"
else
    echo "BCB gravado. Reinicie manualmente quando quiser."
fi
