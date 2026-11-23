# Exercises the program macros on a big-endian ISA.
        add  x1, x15, x15   # x15 is constant all-ones, so x1 = -2
        sltu x2, x0, x1     # 0 < 0xfffffffe
        getm x3, 1          # mark resets to 0x5a, so x3 = 0x5b
        setm x2, 0x30       # mark = 1 ^ 0x30
end:    blt  x15, x0, end   # -1 < 0, so this spins: halt
