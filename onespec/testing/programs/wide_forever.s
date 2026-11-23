# Loops forever: the jump never targets itself.
top:    nop
        blt  x15, x0, top   # -1 < 0
