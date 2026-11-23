# Squares 7 by adding it to itself 7 times.
        ldi  a0, 0          # result
        ldi  a1, 7          # counter
loop:   addi a0, a0, 7
        addi a1, a1, -1
        bnz  a1, loop
done:   jal  zero, done     # halt
