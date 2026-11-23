//! A UART written by hand against its contract: OneSpec's custom-logic path.
//! STATUS reads how many bytes were written to DATA, mod 256, which the
//! `count` output shows too; DATA reads the `rx` input.

#![no_std]

use uart_contract::{DATA, STATUS, Word};

#[derive(Debug, Default)]
pub struct Uart {
    count: u8,
    rx: u8,
}

impl uart_contract::Uart for Uart {
    fn read(&mut self, offset: Word) -> u8 {
        match offset {
            DATA => self.rx,
            STATUS => self.count,
            _ => 0,
        }
    }

    fn write(&mut self, offset: Word, _value: u8) {
        if offset == DATA {
            self.count = self.count.wrapping_add(1);
        }
    }

    fn set_rx(&mut self, value: u8) {
        self.rx = value;
    }

    fn count(&self) -> u8 {
        self.count
    }
}
