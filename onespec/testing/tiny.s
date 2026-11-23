# tiny has no jumps: this runs, then the zeros after it (mov r0, r0), and
# wraps around its 256 bytes of memory, again and again.
        add  r1, r2        # r1 = 0
        ld   r2, r1        # r2 = the first two bytes, little-endian
        add  r3, r2
        add  r3, r3
        mov  r0, r3
        ld   r1, r0
