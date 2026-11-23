# Copies standard input to the console, a byte at a time, through the
# input device.
loop:   lbk  x1, INPUT_STATUS(x0), 0    # 1 while a byte is waiting
        blt  x0, x1, copy
end:    jmp  end
copy:   lbk  x1, INPUT_DATA(x0), 0
        sb   x1, CONSOLE_DATA(x0)
        jmp  loop
