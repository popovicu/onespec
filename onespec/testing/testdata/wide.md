# wide

| Property | Value |
| --- | --- |
| Instruction width | 32 bits |
| Word width | 32 bits |
| Address width | 32 bits |
| Byte order | big endian |

## Registers

### x

16 registers of 32 bits.

| Register | Alias | Note |
| --- | --- | --- |
| `x0` |  |  |
| `x1` |  |  |
| `x2` |  |  |
| `x3` |  |  |
| `x4` |  |  |
| `x5` |  |  |
| `x6` |  |  |
| `x7` |  |  |
| `x8` |  |  |
| `x9` |  |  |
| `x10` |  |  |
| `x11` |  |  |
| `x12` |  |  |
| `x13` |  |  |
| `x14` |  |  |
| `x15` |  | always 0xffffffff |

### f

3 registers of 32 bits.

| Register | Alias | Note |
| --- | --- | --- |
| `f0` | `fa` |  |
| `f1` | `fb` |  |
| `f2` | `fc` |  |

### State

Registers outside the register files, which semantics name directly.

| Register | Reset |
| --- | --- |
| `mark` | 0x5a |
| `epc` | 0x0 |

## Formats

### R

| 31–26 | 25–22 | 21–18 | 17–14 | 13–6 | 5–0 |
| --- | --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `rs2` | `fn` | `sub` |
| fixed | register in x | register in x | register in x | fixed | fixed |

### FX

| 31–26 | 25–24 | 23–22 | 21–18 | 17–0 |
| --- | --- | --- | --- | --- |
| `op` | `fd` | `fs` | `xs` | `imm` |
| fixed | register in f | register in f | register in x | signed immediate |

### M

| 31–26 | 25–22 | 21–18 | 17–6 | 5–0 |
| --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `off` | `k` |
| fixed | register in x | register in x | signed immediate | immediate |

### S

| 31–26 | 25–22 | 21–18 | 17–0 |
| --- | --- | --- | --- |
| `op` | `rs2` | `rs1` | `off` |
| fixed | register in x | register in x | signed immediate |

### B

| 31–26 | 25–22 | 21–18 | 17–0 |
| --- | --- | --- | --- |
| `op` | `rs1` | `rs2` | `off` |
| fixed | register in x | register in x | signed immediate |

### N

| 31–0 |
| --- |
| `op` |
| fixed |

### U

| 31–26 | 25–22 | 21–0 |
| --- | --- | --- |
| `op` | `rd` | `imm` |
| fixed | register in x | immediate |

### JL

| 31–26 | 25–22 | 21–0 |
| --- | --- | --- |
| `op` | `rd` | `off` |
| fixed | register in x | signed immediate |

### JA

| 31–26 | 25–0 |
| --- | --- |
| `op` | `target` |
| fixed | immediate |

## Interrupts

Before each instruction, if a device's interrupt line is high and
`mark & 1` holds, the machine does this, then goes on at the `pc` it sets:

```
let back = pc; epc <- back; mark <- mark ^ 1; pc <- 0x4
```

## Instructions

| Instruction | Format | Assembly |
| --- | --- | --- |
| [`add`](#add) | R | `add {rd}, {rs1}, {rs2}` |
| [`sltu`](#sltu) | R | `sltu {rd}, {rs1}, {rs2}` |
| [`fadd`](#fadd) | FX | `fadd {fd}, {fs}, {xs}, {imm}` |
| [`lbk`](#lbk) | M | `lbk {rd}, {off}({rs1}), {k}` |
| [`jalr`](#jalr) | M | `jalr {rd}, {off}({rs1}), {k}` |
| [`sw`](#sw) | S | `sw {rs2}, {off}({rs1})` |
| [`blt`](#blt) | B | `blt {rs1}, {rs2}, {off}` |
| [`nop`](#nop) | N | `nop` |
| [`mmv`](#mmv) | S | `mmv {off}({rs1}), ({rs2})` |
| [`addi`](#addi) | S | `add {rs2}, {rs1}, {off}` |
| [`jmp`](#jmp) | JA | `jmp {target}` |
| [`sub`](#sub) | R | `sub {rd}, {rs1}, {rs2}` |
| [`and`](#and) | R | `and {rd}, {rs1}, {rs2}` |
| [`or`](#or) | R | `or {rd}, {rs1}, {rs2}` |
| [`xor`](#xor) | R | `xor {rd}, {rs1}, {rs2}` |
| [`sll`](#sll) | R | `sll {rd}, {rs1}, {rs2}` |
| [`srl`](#srl) | R | `srl {rd}, {rs1}, {rs2}` |
| [`sra`](#sra) | R | `sra {rd}, {rs1}, {rs2}` |
| [`slt`](#slt) | R | `slt {rd}, {rs1}, {rs2}` |
| [`lw`](#lw) | S | `lw {rs2}, {off}({rs1})` |
| [`sb`](#sb) | S | `sb {rs2}, {off}({rs1})` |
| [`jal`](#jal) | JL | `jal {rd}, {off}` |
| [`lui`](#lui) | U | `lui {rd}, {imm}` |
| [`setm`](#setm) | U | `setm {rd}, {imm}` |
| [`getm`](#getm) | U | `getm {rd}, {imm}` |
| [`reti`](#reti) | N | `reti` |

### add

```
add {rd}, {rs1}, {rs2}
```

| 31–26 | 25–22 | 21–18 | 17–14 | 13–6 | 5–0 |
| --- | --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `rs2` | `fn` | `sub` |
| `000000` |  |  |  | `00000001` | `000000` |

```
rd <- rs1 + rs2; pc <- pc + 4
```

### sltu

```
sltu {rd}, {rs1}, {rs2}
```

| 31–26 | 25–22 | 21–18 | 17–14 | 13–6 | 5–0 |
| --- | --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `rs2` | `fn` | `sub` |
| `000000` |  |  |  | `00000001` | `000001` |

```
rd <- (rs1 <u rs2) ? 1 : 0; pc <- pc + 4
```

### fadd

```
fadd {fd}, {fs}, {xs}, {imm}
```

| 31–26 | 25–24 | 23–22 | 21–18 | 17–0 |
| --- | --- | --- | --- | --- |
| `op` | `fd` | `fs` | `xs` | `imm` |
| `000001` |  |  |  |  |

```
fd <- fs + xs + imm; pc <- pc + 4
```

### lbk

```
lbk {rd}, {off}({rs1}), {k}
```

| 31–26 | 25–22 | 21–18 | 17–6 | 5–0 |
| --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `off` | `k` |
| `000010` |  |  |  |  |

```
rd <- mem8[rs1 + off] << k; pc <- pc + 4
```

### jalr

```
jalr {rd}, {off}({rs1}), {k}
```

| 31–26 | 25–22 | 21–18 | 17–6 | 5–0 |
| --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `off` | `k` |
| `000011` |  |  |  |  |

```
let t = rs1 + off; rd <- pc + k; pc <- t
```

### sw

```
sw {rs2}, {off}({rs1})
```

| 31–26 | 25–22 | 21–18 | 17–0 |
| --- | --- | --- | --- |
| `op` | `rs2` | `rs1` | `off` |
| `000100` |  |  |  |

```
mem32[rs1 + off] <- rs2; pc <- pc + 4
```

### blt

```
blt {rs1}, {rs2}, {off}
```

| 31–26 | 25–22 | 21–18 | 17–0 |
| --- | --- | --- | --- |
| `op` | `rs1` | `rs2` | `off` |
| `000101` |  |  |  |

```
if rs1 <s rs2 { pc <- pc + off } else { pc <- pc + 4 }
```

### nop

Does nothing.

Docs may span lines.

```
nop
```

| 31–0 |
| --- |
| `op` |
| `11111111111111111111111111111111` |

```
pc <- pc + 4
```

### mmv

```
mmv {off}({rs1}), ({rs2})
```

| 31–26 | 25–22 | 21–18 | 17–0 |
| --- | --- | --- | --- |
| `op` | `rs2` | `rs1` | `off` |
| `000110` |  |  |  |

```
mem8[rs1 + off] <- mem8[rs2]; pc <- pc + 4
```

### addi

```
add {rs2}, {rs1}, {off}
```

| 31–26 | 25–22 | 21–18 | 17–0 |
| --- | --- | --- | --- |
| `op` | `rs2` | `rs1` | `off` |
| `000111` |  |  |  |

```
rs2 <- rs1 + off; pc <- pc + 4
```

### jmp

```
jmp {target}
```

| 31–26 | 25–0 |
| --- | --- |
| `op` | `target` |
| `001000` |  |

```
pc <- target << 2
```

### sub

```
sub {rd}, {rs1}, {rs2}
```

| 31–26 | 25–22 | 21–18 | 17–14 | 13–6 | 5–0 |
| --- | --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `rs2` | `fn` | `sub` |
| `000000` |  |  |  | `00000001` | `000010` |

```
rd <- rs1 - rs2; pc <- pc + 4
```

### and

```
and {rd}, {rs1}, {rs2}
```

| 31–26 | 25–22 | 21–18 | 17–14 | 13–6 | 5–0 |
| --- | --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `rs2` | `fn` | `sub` |
| `000000` |  |  |  | `00000001` | `000011` |

```
rd <- rs1 & rs2; pc <- pc + 4
```

### or

```
or {rd}, {rs1}, {rs2}
```

| 31–26 | 25–22 | 21–18 | 17–14 | 13–6 | 5–0 |
| --- | --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `rs2` | `fn` | `sub` |
| `000000` |  |  |  | `00000001` | `000100` |

```
rd <- rs1 | rs2; pc <- pc + 4
```

### xor

```
xor {rd}, {rs1}, {rs2}
```

| 31–26 | 25–22 | 21–18 | 17–14 | 13–6 | 5–0 |
| --- | --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `rs2` | `fn` | `sub` |
| `000000` |  |  |  | `00000001` | `000101` |

```
rd <- rs1 ^ rs2; pc <- pc + 4
```

### sll

```
sll {rd}, {rs1}, {rs2}
```

| 31–26 | 25–22 | 21–18 | 17–14 | 13–6 | 5–0 |
| --- | --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `rs2` | `fn` | `sub` |
| `000000` |  |  |  | `00000001` | `000110` |

```
rd <- rs1 << rs2; pc <- pc + 4
```

### srl

```
srl {rd}, {rs1}, {rs2}
```

| 31–26 | 25–22 | 21–18 | 17–14 | 13–6 | 5–0 |
| --- | --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `rs2` | `fn` | `sub` |
| `000000` |  |  |  | `00000001` | `000111` |

```
rd <- rs1 >>u rs2; pc <- pc + 4
```

### sra

```
sra {rd}, {rs1}, {rs2}
```

| 31–26 | 25–22 | 21–18 | 17–14 | 13–6 | 5–0 |
| --- | --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `rs2` | `fn` | `sub` |
| `000000` |  |  |  | `00000001` | `001000` |

```
rd <- rs1 >>s rs2; pc <- pc + 4
```

### slt

```
slt {rd}, {rs1}, {rs2}
```

| 31–26 | 25–22 | 21–18 | 17–14 | 13–6 | 5–0 |
| --- | --- | --- | --- | --- | --- |
| `op` | `rd` | `rs1` | `rs2` | `fn` | `sub` |
| `000000` |  |  |  | `00000001` | `001001` |

```
rd <- (rs1 <s rs2) ? 1 : 0; pc <- pc + 4
```

### lw

```
lw {rs2}, {off}({rs1})
```

| 31–26 | 25–22 | 21–18 | 17–0 |
| --- | --- | --- | --- |
| `op` | `rs2` | `rs1` | `off` |
| `001001` |  |  |  |

```
rs2 <- mem32[rs1 + off]; pc <- pc + 4
```

### sb

```
sb {rs2}, {off}({rs1})
```

| 31–26 | 25–22 | 21–18 | 17–0 |
| --- | --- | --- | --- |
| `op` | `rs2` | `rs1` | `off` |
| `001010` |  |  |  |

```
mem8[rs1 + off] <- rs2; pc <- pc + 4
```

### jal

```
jal {rd}, {off}
```

| 31–26 | 25–22 | 21–0 |
| --- | --- | --- |
| `op` | `rd` | `off` |
| `001011` |  |  |

```
rd <- pc + 4; pc <- pc + off
```

### lui

```
lui {rd}, {imm}
```

| 31–26 | 25–22 | 21–0 |
| --- | --- | --- |
| `op` | `rd` | `imm` |
| `001100` |  |  |

```
rd <- imm << 10; pc <- pc + 4
```

### setm

```
setm {rd}, {imm}
```

| 31–26 | 25–22 | 21–0 |
| --- | --- | --- |
| `op` | `rd` | `imm` |
| `001101` |  |  |

```
mark <- rd ^ imm; pc <- pc + 4
```

### getm

```
getm {rd}, {imm}
```

| 31–26 | 25–22 | 21–0 |
| --- | --- | --- |
| `op` | `rd` | `imm` |
| `001110` |  |  |

```
rd <- mark + imm; pc <- pc + 4
```

### reti

Returns from an interrupt.

```
reti
```

| 31–0 |
| --- |
| `op` |
| `11111111111111111111111111111110` |

```
pc <- epc; mark <- mark | 1
```

