# Writes 5, 4, ..., 1 to an array at 0x100, then sums it back into a0.
        ldi  t0, 0
        ldh  t0, 1          # t0 = 0x100
        ldi  a1, 5
        add  a2, t0, zero
fill:   sw   a1, 0(a2)
        addi a2, a2, 2
        addi a1, a1, -1
        bnz  a1, fill
        ldi  a0, 0
        ldi  a1, 5
sum:    lw   t1, 0(t0)
        add  a0, a0, t1
        addi t0, t0, 2
        addi a1, a1, -1
        bnz  a1, sum
done:   jal  zero, done
