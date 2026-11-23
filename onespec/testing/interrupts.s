# Counts interrupts from the ticker: three, then halts.
        jmp  start
# The handler, at 0x4, where wide takes interrupts.
        add  x5, x5, 1
        sb   x0, 0(x7)          # acknowledge the ticker
        reti
start:  add  x7, x0, TICKER_PENDING
        add  x6, x0, 3
        setm x0, 1              # mark = 1: interrupts on
# A wait of two instructions: one that jumps to itself would halt.
wait:   nop
        blt  x5, x6, wait
end:    blt  x15, x0, end
