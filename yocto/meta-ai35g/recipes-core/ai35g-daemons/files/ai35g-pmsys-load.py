#!/usr/bin/env python3
"""Load SharkLE Cortex-M4 pm_sys firmware from local eMMC, enable deep sleep,
and silence Marlin2 WCN default ARM diagnostic logging (AT+ARMLOG=0).

No proprietary blobs are stored in the OS image: this helper reads pm_sys
from /dev/disk/by-partlabel/pm_sys (trimmed before its AVB0 footer), validates
the Cortex-M4 vector table, copies it to CM4 IRAM at 0x50800000, and releases
AON_APB_CM4_SYS_SOFT_RST BIT(0). /sys/power/mem_sleep is switched to "deep"
only after the CM4 reports sleeping and SP_SYS_DSLP_ENA == 1.

In addition, Marlin2 (wcnmodem.bin) boots with +ARMLOG: 1 enabled by default,
which streams 2 KiB log chunks over SIPC CH_LOG every ~2.5s via mailbox IRQ
101 and aborts AP/PUB deep sleep hundreds of times per hour. Sending
AT+ARMLOG=0 and AT+LOGLEVEL=0 over SIPC CH_PIPE bufid=5 (matching stock
Android wcnd/connmgr) silences CH_LOG so AP, PUB (DDR), and WCN all enter
deep sleep cleanly while keeping Bluetooth and Wi-Fi functional.
"""
import mmap
import os
import re
import struct
import sys
import time

PART_PATH = "/dev/disk/by-partlabel/pm_sys"
CM4_IRAM_BASE = 0x50800000
CM4_IRAM_MAX = 0xEC00
AON_APB_BASE = 0x402E0000
AON_APB_SET_BASE = 0x402E1000
REG_AON_EB1 = 0x0004
REG_AON_EB2 = 0x00B0
BIT_AON_EB1_DMA_NORMAL = 1 << 22
BIT_AON_EB2_BSMTMR = 1 << 14
REG_CM4_SOFT_RST = 0x0114
REG_CM4_STATUS = 0x0588
CM4_RST_MASK = (1 << 4) | 1  # CM4_SYS_SOFT_RST | CM4_CORE_SOFT_RST
PMU_APB_BASE = 0x402B0000
REG_SP_SYS_DSLP_ENA = 0x0218
MEM_SLEEP_PATH = "/sys/power/mem_sleep"

WCN_DEV_DIR = "/sys/bus/platform/devices/88000000.wcn"
WCN_SMEM_PHYS = 0x88000000
WCN_PIPE_DEFAULT_OFF = 0x00180000
WCN_PIPE_MMAP_LEN = 0x50000
WCN_PIPE_CH = 4
WCN_PIPE_AT_BUFID = 5
MBOX_INBOX_BASE = 0x400A0000
MBOX_WCN_CORE = 5
SMSG_TYPE_EVENT = 4
SMSG_EVENT_SBUF_WRPTR = 1
SMSG_EVENT_SBUF_RDPTR = 2


def rd32(fd: int, addr: int) -> int:
    m = mmap.mmap(
        fd,
        0x1000,
        mmap.MAP_SHARED,
        mmap.PROT_READ | mmap.PROT_WRITE,
        offset=addr & ~0xFFF,
    )
    try:
        return struct.unpack_from("<I", m, addr & 0xFFF)[0]
    finally:
        m.close()


def wr32(fd: int, addr: int, val: int) -> None:
    m = mmap.mmap(
        fd,
        0x1000,
        mmap.MAP_SHARED,
        mmap.PROT_READ | mmap.PROT_WRITE,
        offset=addr & ~0xFFF,
    )
    try:
        struct.pack_into("<I", m, addr & 0xFFF, val)
    finally:
        m.close()


def set_mem_sleep_deep() -> None:
    if os.path.exists(MEM_SLEEP_PATH):
        with open(MEM_SLEEP_PATH, "r", encoding="ascii") as f:
            modes = f.read()
        if "deep" in modes:
            with open(MEM_SLEEP_PATH, "w", encoding="ascii") as f:
                f.write("deep\n")


def disable_wcn_armlog(fd: int) -> bool:
    """Silence Marlin2 CP2 default ARM logging (+ARMLOG: 1 -> 0) over CH_PIPE."""
    pwr_path = os.path.join(WCN_DEV_DIR, "power_state")
    sts_path = os.path.join(WCN_DEV_DIR, "status")
    try:
        if open(pwr_path, "r", encoding="ascii").read().strip() != "1":
            return False
    except OSError:
        return False

    pipe_off = None
    for _ in range(60):
        try:
            txt = open(sts_path, "r", encoding="ascii").read()
            m = re.search(
                r"sbuf ch=4 open=1 ready=1 mapped=0x([0-9a-fA-F]+)", txt
            )
            if m:
                pipe_off = int(m.group(1), 16)
                break
        except OSError:
            pass
        time.sleep(0.1)

    if pipe_off is None:
        print(
            "ai35g-pmsys-load: WCN CH_PIPE not ready after 6s; skipping ARMLOG=0",
            file=sys.stderr,
        )
        return False

    smem = mmap.mmap(
        fd,
        WCN_PIPE_MMAP_LEN,
        mmap.MAP_SHARED,
        mmap.PROT_READ | mmap.PROT_WRITE,
        offset=WCN_SMEM_PHYS + pipe_off,
    )
    mbox = mmap.mmap(
        fd,
        0x1000,
        mmap.MAP_SHARED,
        mmap.PROT_READ | mmap.PROT_WRITE,
        offset=MBOX_INBOX_BASE,
    )
    try:
        ringnr = struct.unpack_from("<I", smem, 0)[0]
        if ringnr <= WCN_PIPE_AT_BUFID:
            print(
                f"ai35g-pmsys-load: unexpected CH_PIPE ringnr={ringnr}",
                file=sys.stderr,
            )
            return False

        hdr = 4 + WCN_PIPE_AT_BUFID * 32
        tx_base, tx_size, _, _, rx_base, rx_size, _, _ = struct.unpack_from(
            "<8I", smem, hdr
        )
        tx_off = tx_base - pipe_off
        rx_off = rx_base - pipe_off
        if (
            tx_size < 0x400
            or rx_size < 0x400
            or tx_off < 0
            or rx_off < 0
            or tx_off + tx_size > WCN_PIPE_MMAP_LEN
            or rx_off + rx_size > WCN_PIPE_MMAP_LEN
        ):
            print(
                f"ai35g-pmsys-load: CH_PIPE buf5 out of bounds "
                f"(tx={tx_base:#x}+{tx_size:#x}, rx={rx_base:#x}+{rx_size:#x})",
                file=sys.stderr,
            )
            return False

        def notify_wcn(flag: int) -> None:
            struct.pack_into("<I", mbox, 0x00, MBOX_WCN_CORE)
            struct.pack_into(
                "<I",
                mbox,
                0x04,
                WCN_PIPE_CH | (SMSG_TYPE_EVENT << 8) | (flag << 16),
            )
            struct.pack_into("<I", mbox, 0x08, WCN_PIPE_AT_BUFID)
            struct.pack_into("<I", mbox, 0x0C, 1)

        def send_at(cmd: str) -> bytes:
            _, _, _, tx_wr, _, _, rx_rd, rx_wr = struct.unpack_from(
                "<8I", smem, hdr
            )
            if rx_wr != rx_rd:
                struct.pack_into("<I", smem, hdr + 24, rx_wr)
                notify_wcn(SMSG_EVENT_SBUF_RDPTR)

            # Byte-by-byte writes avoid unaligned STP/STR SIGBUS on O_SYNC /dev/mem
            data = cmd.encode("ascii")
            for i, b in enumerate(data):
                smem[tx_off + ((tx_wr + i) % tx_size)] = b
            tx_wr = (tx_wr + len(data)) & 0xFFFFFFFF
            struct.pack_into("<I", smem, hdr + 12, tx_wr)
            notify_wcn(SMSG_EVENT_SBUF_WRPTR)

            avail = 0
            rx_rd2 = rx_wr2 = 0
            for _ in range(25):
                time.sleep(0.02)
                _, _, _, _, _, _, rx_rd2, rx_wr2 = struct.unpack_from(
                    "<8I", smem, hdr
                )
                avail = (rx_wr2 - rx_rd2) & 0xFFFFFFFF
                if avail:
                    time.sleep(0.02)
                    _, _, _, _, _, _, rx_rd2, rx_wr2 = struct.unpack_from(
                        "<8I", smem, hdr
                    )
                    avail = (rx_wr2 - rx_rd2) & 0xFFFFFFFF
                    break

            out = bytearray()
            for i in range(min(avail, 256)):
                out.append(smem[rx_off + ((rx_rd2 + i) % rx_size)])
            if avail:
                struct.pack_into("<I", smem, hdr + 24, rx_wr2)
                notify_wcn(SMSG_EVENT_SBUF_RDPTR)
            return bytes(out)

        for attempt in range(5):
            q = send_at("AT+ARMLOG?\r")
            if b"+ARMLOG: 0" in q:
                lv = send_at("AT+LOGLEVEL?\r")
                if b"+LOGLEVEL: 0" not in lv:
                    send_at("AT+LOGLEVEL=0\r")
                print("ai35g-pmsys-load: Marlin2 ARMLOG=0, LOGLEVEL=0 already active")
                return True
            if b"+ARMLOG:" in q or attempt >= 1:
                r1 = send_at("AT+ARMLOG=0\r")
                r2 = send_at("AT+LOGLEVEL=0\r")
                v1 = send_at("AT+ARMLOG?\r")
                v2 = send_at("AT+LOGLEVEL?\r")
                if b"+ARMLOG: 0" in v1:
                    r1_s = r1.rstrip(b"\x00").decode("ascii", "replace")
                    lv_s = v2.rstrip(b"\x00").decode("ascii", "replace")
                    print(
                        f"ai35g-pmsys-load: Marlin2 ARMLOG=0, LOGLEVEL=0 verified "
                        f"(r1={r1_s}, lv={lv_s})"
                    )
                    return True
            time.sleep(0.2)

        print(
            "ai35g-pmsys-load: Marlin2 did not acknowledge AT+ARMLOG=0",
            file=sys.stderr,
        )
        return False
    finally:
        smem.close()
        mbox.close()


def main() -> int:
    wcn_only = "--wcn-quiet" in sys.argv[1:]
    fd = os.open("/dev/mem", os.O_RDWR | os.O_SYNC)
    try:
        if wcn_only:
            disable_wcn_armlog(fd)
            return 0

        rst = rd32(fd, AON_APB_BASE + REG_CM4_SOFT_RST)
        sts = rd32(fd, AON_APB_BASE + REG_CM4_STATUS)
        sp_ena = rd32(fd, PMU_APB_BASE + REG_SP_SYS_DSLP_ENA)
        if (rst & 1) == 0 and (sts & 2) and (sp_ena & 1):
            set_mem_sleep_deep()
            print(
                f"ai35g-pmsys-load: already running "
                f"(sts={sts:#x}, sp_dslp_ena={sp_ena:#x})"
            )
            disable_wcn_armlog(fd)
            return 0

        if not os.path.exists(PART_PATH):
            print(
                f"ai35g-pmsys-load: missing {PART_PATH}; keeping s2idle",
                file=sys.stderr,
            )
            disable_wcn_armlog(fd)
            return 1

        real_dev = os.path.realpath(PART_PATH)
        with open(real_dev, "rb") as f:
            raw = f.read(0x10000)

        avb_off = raw.find(b"AVB0", 0x4000, CM4_IRAM_MAX)
        if avb_off < 0:
            print(
                "ai35g-pmsys-load: AVB0 footer not found in expected window; "
                "keeping s2idle",
                file=sys.stderr,
            )
            disable_wcn_armlog(fd)
            return 2

        fw = raw[:avb_off]
        sp, reset = struct.unpack_from("<II", fw, 0)
        if not (0x100 <= sp <= 0x10000) or (reset & 1) == 0 or reset >= avb_off:
            print(
                f"ai35g-pmsys-load: invalid CM4 vector table "
                f"(sp={sp:#x}, reset={reset:#x}, len={avb_off:#x})",
                file=sys.stderr,
            )
            disable_wcn_armlog(fd)
            return 3

        wr32(fd, AON_APB_SET_BASE + REG_AON_EB1, BIT_AON_EB1_DMA_NORMAL)
        wr32(fd, AON_APB_SET_BASE + REG_AON_EB2, BIT_AON_EB2_BSMTMR)
        wr32(fd, AON_APB_BASE + REG_CM4_SOFT_RST, rst | CM4_RST_MASK)
        time.sleep(0.01)

        iram = mmap.mmap(
            fd,
            CM4_IRAM_MAX,
            mmap.MAP_SHARED,
            mmap.PROT_READ | mmap.PROT_WRITE,
            offset=CM4_IRAM_BASE,
        )
        try:
            for off in range(0, avb_off, 4):
                struct.pack_into("<I", iram, off, struct.unpack_from("<I", fw, off)[0])
            for off in range(avb_off, CM4_IRAM_MAX, 4):
                struct.pack_into("<I", iram, off, 0)
        finally:
            iram.close()

        wr32(fd, AON_APB_BASE + REG_CM4_SOFT_RST, (rst & ~CM4_RST_MASK) | 1)
        time.sleep(0.01)
        wr32(fd, AON_APB_BASE + REG_CM4_SOFT_RST, rst & ~CM4_RST_MASK)

        for _ in range(40):
            time.sleep(0.05)
            sts = rd32(fd, AON_APB_BASE + REG_CM4_STATUS)
            sp_ena = rd32(fd, PMU_APB_BASE + REG_SP_SYS_DSLP_ENA)
            if (sts & 2) and (sp_ena & 1):
                set_mem_sleep_deep()
                print(
                    f"ai35g-pmsys-load: loaded {avb_off} bytes from {real_dev} "
                    f"(sts={sts:#x}, sp_dslp_ena={sp_ena:#x}); mem_sleep=deep"
                )
                disable_wcn_armlog(fd)
                return 0

        print(
            f"ai35g-pmsys-load: CM4 did not enter ready state "
            f"(sts={sts:#x}, sp_dslp_ena={sp_ena:#x}); keeping s2idle",
            file=sys.stderr,
        )
        disable_wcn_armlog(fd)
        return 4
    finally:
        os.close(fd)


if __name__ == "__main__":
    raise SystemExit(main())
