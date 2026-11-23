//! Test input: DATA reads the simulator's standard input, a byte at a
//! time, and 0 at its end; STATUS reads 1 while a byte is waiting. Uses
//! `std`, so it belongs in systems that run on a host.

use stdin_contract::{DATA, STATUS, Word};

#[derive(Debug, Default)]
pub struct Stdin {
    /// The next byte, or `Some(None)` at the end; `None` until looked at.
    waiting: Option<Option<u8>>,
}

fn next_byte() -> Option<u8> {
    let mut byte = [0];
    match std::io::Read::read(&mut std::io::stdin(), &mut byte) {
        Ok(1) => Some(byte[0]),
        _ => None,
    }
}

impl stdin_contract::Stdin for Stdin {
    fn read(&mut self, offset: Word) -> u8 {
        let waiting = *self.waiting.get_or_insert_with(next_byte);
        match offset {
            DATA => {
                // Taken: the byte after it waits next.
                if waiting.is_some() {
                    self.waiting = None;
                }
                waiting.unwrap_or(0)
            }
            STATUS => waiting.is_some() as u8,
            _ => 0,
        }
    }

    fn write(&mut self, _offset: Word, _value: u8) {}
}
