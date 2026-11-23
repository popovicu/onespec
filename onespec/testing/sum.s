# Adds 1 + 2 + ... + 10 into x1, where OSA leaves main's value; sum.osa
# is the same in OSA. x15 always reads all ones.
        add  x1, x15, 1         # sum = 0
        add  x2, x15, 11        # i = 10
loop:   add  x1, x1, x2
        add  x2, x2, -1
        blt  x15, x2, loop      # while i >= 0
end:    jmp  end
