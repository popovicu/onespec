# Builds a 16-bit constant and shifts it both ways.
        ldi  a0, 0xCD
        ldh  a0, 0xAB       # a0 = 0xabcd
        ldi  t0, 4
        srl  a1, a0, t0     # zeros shifted in
        sra  a2, a0, t0     # sign bits shifted in
        sltu t1, a1, a2     # 0x0abc < 0xfabc
        slt  t0, a1, a2     # but 0x0abc > -0x0544
done:   jal  zero, done
