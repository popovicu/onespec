# Prints a greeting on the board's console, one character at a time.
        ldi  t0, CONSOLE_DATA & 0xFF
        ldh  t0, CONSOLE_DATA >> 8
        ldi  a0, 72         # H
        sw   a0, 0(t0)
        ldi  a0, 101        # e
        sw   a0, 0(t0)
        ldi  a0, 108        # l
        sw   a0, 0(t0)
        sw   a0, 0(t0)      # l
        ldi  a0, 111        # o
        sw   a0, 0(t0)
        ldi  a0, 44         # ,
        sw   a0, 0(t0)
        ldi  a0, 32         # space
        sw   a0, 0(t0)
        ldi  a0, 73         # I
        sw   a0, 0(t0)
        ldi  a0, 111        # o
        sw   a0, 0(t0)
        ldi  a0, 116        # t
        sw   a0, 0(t0)
        ldi  a0, 97         # a
        sw   a0, 0(t0)
        ldi  a0, 33         # !
        sw   a0, 0(t0)
        ldi  a0, 10         # newline
        sw   a0, 0(t0)
done:   jal  zero, done
