# Adds 1 + 2 + ... + 10 into a0.
        ldi  a0, 0          # sum
        ldi  a1, 10         # counter
loop:   add  a0, a0, a1
        addi a1, a1, -1
        bnz  a1, loop
done:   jal  zero, done     # halt
