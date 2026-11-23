# wide_system

Devices on the bus of the `wide` ISA.

## Address map

| Device | Kind | From | To | Size |
| --- | --- | --- | --- | --- |
| [`mem`](#mem) | ram | `0x00000000` | `0x00003fff` | 16384 bytes |
| [`serial`](#serial) | console | `0x00010000` | `0x00010003` | 4 bytes |
| [`pins`](#pins) | pins | `0x00010010` | `0x00010013` | 4 bytes |
| [`uart`](#uart) | uart | `0x00010020` | `0x00010021` | 2 bytes |
| [`gpio`](#gpio) | gpio | `0x00010030` | `0x00010031` | 2 bytes |
| [`timer`](#timer) | timer | `0x00010040` | `0x00010043` | 4 bytes |
| [`core`](#core) | ident | `0x00010050` | `0x00010050` | 1 bytes |
| [`bank`](#bank) | ram | `0x00020000` | `0x00023fff` | 16384 bytes |

Addresses no device answers read as 0 and ignore writes.

## Devices

### mem

A `ram` at `0x00000000`, 16384 bytes. 16384 bytes of memory.

| Address | Symbol |
| --- | --- |
| `0x00000000` | `MEM` |

### serial

A `console` at `0x00010000`, 4 bytes. Test output: tests check the bytes written to DATA.

| Address | Symbol |
| --- | --- |
| `0x00010000` | `SERIAL` |
| `0x00010000` | `SERIAL_DATA` |

### pins

A `pins` at `0x00010010`, 4 bytes.

| Address | Symbol |
| --- | --- |
| `0x00010010` | `PINS` |
| `0x00010012` | `PINS_COUNT` |
| `0x00010011` | `PINS_IN` |
| `0x00010013` | `PINS_LOG` |
| `0x00010010` | `PINS_OUT` |

| Port | What |
| --- | --- |
| `leds` | output, 8 bits |
| `buttons` | input, 8 bits |

### uart

A `uart` at `0x00010020`, 2 bytes.

| Address | Symbol |
| --- | --- |
| `0x00010020` | `UART` |
| `0x00010020` | `UART_DATA` |
| `0x00010021` | `UART_STATUS` |

| Port | What |
| --- | --- |
| `rx` | input, 8 bits |
| `count` | output, 8 bits |

### gpio

A `gpio` at `0x00010030`, 2 bytes. Eight output pins at OUT, eight input pins at IN.

| Address | Symbol |
| --- | --- |
| `0x00010030` | `GPIO` |
| `0x00010031` | `GPIO_IN` |
| `0x00010030` | `GPIO_OUT` |

| Port | What |
| --- | --- |
| `outputs` | output, 8 bits |
| `inputs` | input, 8 bits |

### timer

A `timer` at `0x00010040`, 4 bytes. Counts instructions at COUNT; a write sets it to 0.

| Address | Symbol |
| --- | --- |
| `0x00010040` | `TIMER` |
| `0x00010040` | `TIMER_COUNT` |

### core

A `ident` at `0x00010050`, 1 bytes.

| Address | Symbol |
| --- | --- |
| `0x00010050` | `CORE` |

| Port | What |
| --- | --- |
| `sel` | output, 8 bits |

### bank

A `ram` at `0x00020000`, 16384 bytes. 16384 bytes of memory.

| Address | Symbol |
| --- | --- |
| `0x00020000` | `BANK` |
