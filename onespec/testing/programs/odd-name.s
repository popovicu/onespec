# A copy of wide.s, under a name that is not an identifier.
        add  x1, x15, x15   # x15 is constant all-ones, so x1 = -2
        sltu x2, x0, x1     # 0 < 0xfffffffe
end:    blt  x15, x0, end   # -1 < 0, so this spins: halt
