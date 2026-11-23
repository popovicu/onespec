//! The hand-written UART, used through its contract and its device target.

use uart_contract::{DATA, STATUS, Uart as _};
use uart_logic::Uart;

#[test]
fn counts_what_is_written_and_reads_rx() {
    let mut uart = Uart::default();
    uart.write(DATA, b'h');
    uart.write(DATA, b'i');
    uart.write(STATUS, b'!');
    assert_eq!((uart.read(STATUS), uart.count()), (2, 2));
    uart.set_rx(b'x');
    assert_eq!((uart.read(DATA), uart.read(DATA)), (b'x', b'x'), "a level, not taken by reading");
}
