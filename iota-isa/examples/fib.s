# Prints the first 25 Fibonacci numbers in decimal, one per line, on the
# board's console. Iota has no divide, so each digit comes from repeated
# subtraction.

# State lives on the stack: a at 0(sp), b at 2(sp), numbers left at 4(sp).
STACK = RAM + RAM_SIZE      # the stack grows down from the top of RAM
start:  ldi  sp, STACK & 0xFF
        ldh  sp, STACK >> 8
        addi sp, sp, -6
        ldi  a0, 0
        sw   a0, 0(sp)      # a = 0
        ldi  a0, 1
        sw   a0, 2(sp)      # b = 1
        ldi  a0, 25
        sw   a0, 4(sp)
loop:   lw   a0, 0(sp)
        jal  ra, print      # print a
        lw   a0, 0(sp)
        lw   a1, 2(sp)
        add  a2, a0, a1
        sw   a1, 0(sp)      # a = b
        sw   a2, 2(sp)      # b = a + b
        lw   a0, 4(sp)
        addi a0, a0, -1
        sw   a0, 4(sp)
        bnz  a0, loop
done:   jal  zero, done

# print(a0): writes a0 in decimal and a newline. Clobbers every register
# but sp. a2 says whether a digit has been written, to skip leading zeros.
print:  addi sp, sp, -2
        sw   ra, 0(sp)
        ldi  a2, 0
        ldi  a1, 0x10
        ldh  a1, 0x27       # 10000
        jal  t0, digit
        ldi  a1, 0xE8
        ldh  a1, 0x03       # 1000
        jal  t0, digit
        ldi  a1, 100
        jal  t0, digit
        ldi  a1, 10
        jal  t0, digit
        ldi  a2, 1          # the last digit is written even if it is 0
        ldi  a1, 1
        jal  t0, digit
        ldi  t1, CONSOLE_DATA & 0xFF
        ldh  t1, CONSOLE_DATA >> 8
        ldi  ra, 10         # newline
        sw   ra, 0(t1)
        lw   ra, 0(sp)
        addi sp, sp, 2
        jalr zero, ra, 0

# digit(a0, a1): subtracts the power of ten a1 from a0 as often as it
# fits and writes the count as a digit. Called with t0 as the link
# register, so that print keeps ra.
digit:  ldi  ra, 48         # '0'
again:  sltu t1, a0, a1
        bnz  t1, write
        sub  a0, a0, a1
        addi ra, ra, 1
        ldi  a2, 1
        jal  zero, again
write:  bz   a2, skip
        ldi  t1, CONSOLE_DATA & 0xFF
        ldh  t1, CONSOLE_DATA >> 8
        sw   ra, 0(t1)
skip:   jalr zero, t0, 0
