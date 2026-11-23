# Adds 1 to 10 into r1.
        addi r1, r0, 0      # sum
        addi r2, r0, 10     # n
loop:   add  r1, r1, r2
        addi r2, r2, -1
        bnz  r2, loop
done:   bz   r0, done       # halt: jump to itself
