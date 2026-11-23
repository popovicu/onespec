# Writes "Hi" to the serial device, shows it on the pins, and sends "i" on
# the hand-written UART.
        add  x1, x0, SERIAL_DATA - 3   # big-endian: a word's low byte is its last
        add  x2, x0, 0x48              # H
        sw   x2, 0(x1)
        add  x2, x0, 0x69              # i
        sw   x2, 0(x1)
        add  x1, x0, PINS_OUT - 3
        sw   x2, 0(x1)
        add  x1, x0, UART_DATA - 3
        sw   x2, 0(x1)
end:    blt  x15, x0, end
