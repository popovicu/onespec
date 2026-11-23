# Recursive Fibonacci: a0 = fib(10). Exercises calls, the stack, and
# memory. The stack starts at the top of memory (sp = 0 wraps to 0xfffe).
        ldi  sp, 0
        ldi  a0, 10
        jal  ra, fib
done:   jal  zero, done

# fib(a0) -> a0
fib:    ldi  t0, 2
        slt  t0, a0, t0
        bnz  t0, ret        # fib(n) = n for n < 2
        addi sp, sp, -6     # save ra, n, and fib(n - 1)
        sw   ra, 0(sp)
        sw   a0, 2(sp)
        addi a0, a0, -1
        jal  ra, fib
        sw   a0, 4(sp)
        lw   a0, 2(sp)
        addi a0, a0, -2
        jal  ra, fib
        lw   t0, 4(sp)
        add  a0, a0, t0
        lw   ra, 0(sp)
        addi sp, sp, 6
ret:    jalr zero, ra, 0
