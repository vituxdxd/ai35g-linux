.section .text.head, "ax"
.globl _start
_start:
    /* Valid ARM64 Linux Image header (legacy TEXT_OFFSET = 0x80000) */
    b   shim_entry
    .long 0
    .quad 0x80000                 /* text_offset (matches U-Boot 0x80080000) */
    .quad 0x03600000              /* image_size */
    .quad 0x0a                    /* flags: LE, 4K pages, anywhere */
    .quad 0, 0, 0
    .ascii "ARM\x64"
    .long 0

.align 6
shim_entry:
    /* Preserve FDT pointer x0 */
    mov x19, x0

    /* src = _start + 0x1000, dst = 0x82000000, len = rounded up KSZ */
    adr x20, _start
    add x20, x20, #0x1000
    mov x21, #0x82000000
    ldr x22, payload_len

    /* Copy 16 bytes at a time (0x80081000..0x81600000 -> 0x82000000..0x83580000: zero overlap!) */
    mov x9, x20
    mov x10, x21
    mov x11, x22
1:
    ldp x12, x13, [x9], #16
    stp x12, x13, [x10], #16
    subs x11, x11, #16
    b.gt 1b

    /* Clean D-cache to PoC for [dst, dst + len) (64-byte line on Cortex-A53) */
    mov x9, x21
    add x10, x21, x22
2:
    dc cvac, x9
    add x9, x9, #64
    cmp x9, x10
    b.lo 2b

    dsb sy
    ic iallu
    dsb sy
    isb

    /* Jump cleanly to Linux 7.4 primary_entry at 0x82000000 */
    mov x0, x19
    mov x1, xzr
    mov x2, xzr
    mov x3, xzr
    br  x21

.align 3
payload_len:
    .quad 22374464
