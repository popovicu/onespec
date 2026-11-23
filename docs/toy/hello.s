# Prints the text at msg, up to its 0 byte, on the console.
        lui  r1, CONSOLE_DATA >> 8  # r1: the console's address
        addi r2, r0, msg            # r2: the next character's address
loop:   lbu  r3, 0(r2)
        bz   r3, done
        sb   r3, 0(r1)
        addi r2, r2, 1
        bz   r0, loop
done:   bz   r0, done
msg:    .ascii "Hi, Toy!\n"
        .byte 0
