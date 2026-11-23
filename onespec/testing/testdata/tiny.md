# tiny

| Property | Value |
| --- | --- |
| Instruction width | 8 bits |
| Word width | 16 bits |
| Address width | 8 bits |
| Byte order | little endian |

## Registers

### r

4 registers of 16 bits.

| Register | Alias | Note |
| --- | --- | --- |
| `r0` |  |  |
| `r1` |  |  |
| `r2` |  |  |
| `r3` |  |  |

## Formats

### A

| 7–4 | 3–2 | 1–0 |
| --- | --- | --- |
| `op` | `rd` | `rs` |
| fixed | register in r | register in r |

## Instructions

| Instruction | Format | Assembly |
| --- | --- | --- |
| [`mov`](#mov) | A | `mov {rd}, {rs}` |
| [`add`](#add) | A | `add {rd}, {rs}` |
| [`ld`](#ld) | A | `ld {rd}, {rs}` |
| [`pick`](#pick) | A | `pick {rd}, {rs}` |
| [`keep`](#keep) | A | `keep {rd}, {rs}` |

### mov

```
mov {rd}, {rs}
```

| 7–4 | 3–2 | 1–0 |
| --- | --- | --- |
| `op` | `rd` | `rs` |
| `0000` |  |  |

```
rd <- rs; pc <- pc + 1
```

### add

```
add {rd}, {rs}
```

| 7–4 | 3–2 | 1–0 |
| --- | --- | --- |
| `op` | `rd` | `rs` |
| `0001` |  |  |

```
rd <- rd + rs; pc <- pc + 1
```

### ld

```
ld {rd}, {rs}
```

| 7–4 | 3–2 | 1–0 |
| --- | --- | --- |
| `op` | `rd` | `rs` |
| `0010` |  |  |

```
rd <- mem16[rs]; pc <- pc + 1
```

### pick

```
pick {rd}, {rs}
```

| 7–4 | 3–2 | 1–0 |
| --- | --- | --- |
| `op` | `rd` | `rs` |
| `0011` |  |  |

```
rd <- (rd + rs) ? rs : rd; pc <- pc + 1
```

### keep

```
keep {rd}, {rs}
```

| 7–4 | 3–2 | 1–0 |
| --- | --- | --- |
| `op` | `rd` | `rs` |
| `0100` |  |  |

```
if ~rd { rd <- rs }; pc <- pc + 1
```

