#!/usr/bin/env python3
"""Load SharkLE Cortex-M4 pm_sys firmware from local eMMC and enable deep sleep.

No proprietary blobs are stored in the OS image: this helper reads the firmware
from /dev/disk/by-partlabel/pm_sys (trimmed before its AVB0 footer), validates
the Cortex-M4 vector table, copies it to CM4 IRAM at 0x50800000, and releases
AON_APB_CM4_SYS_SOFT_RST BIT(0). /sys/power/mem_sleep is switched to "deep"
only after the CM4 reports sleeping and SP_SYS_DSLP_ENA == 1.
"""
import mmap
import os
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


def main() -> int:
    fd = os.open("/dev/mem", os.O_RDWR | os.O_SYNC)
    try:
        rst = rd32(fd, AON_APB_BASE + REG_CM4_SOFT_RST)
        sts = rd32(fd, AON_APB_BASE + REG_CM4_STATUS)
        sp_ena = rd32(fd, PMU_APB_BASE + REG_SP_SYS_DSLP_ENA)
        if (rst & 1) == 0 and (sts & 2) and (sp_ena & 1):
            set_mem_sleep_deep()
            print(
                f"ai35g-pmsys-load: already running "
                f"(sts={sts:#x}, sp_dslp_ena={sp_ena:#x})"
            )
            return 0

        if not os.path.exists(PART_PATH):
            print(
                f"ai35g-pmsys-load: missing {PART_PATH}; keeping s2idle",
                file=sys.stderr,
            )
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
            return 2

        fw = raw[:avb_off]
        sp, reset = struct.unpack_from("<II", fw, 0)
        if not (0x100 <= sp <= 0x10000) or (reset & 1) == 0 or reset >= avb_off:
            print(
                f"ai35g-pmsys-load: invalid CM4 vector table "
                f"(sp={sp:#x}, reset={reset:#x}, len={avb_off:#x})",
                file=sys.stderr,
            )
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
                return 0

        print(
            f"ai35g-pmsys-load: CM4 did not enter ready state "
            f"(sts={sts:#x}, sp_dslp_ena={sp_ena:#x}); keeping s2idle",
            file=sys.stderr,
        )
        return 4
    finally:
        os.close(fd)


if __name__ == "__main__":
    raise SystemExit(main())
