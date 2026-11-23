//! Hand-checked behaviour of the shared test devices and of OneSpec's
//! parts, through their contracts.

use gpio_contract::Gpio as _;
use gpio_logic::Gpio;
use pins_contract::{COUNT, IN, LOG, OUT, Pins as _};
use pins_logic::Pins;
use ram_contract::Ram as _;
use ram_logic::Ram;
use timer_contract::Timer as _;
use timer_logic::Timer;

#[test]
fn pins_drive_leds_read_buttons_and_count() {
    let mut pins = Pins::default();
    assert_eq!(pins.count, 0x100, "reset value");
    pins.write(OUT, 0x5A);
    assert_eq!((pins.out, pins.leds(), pins.count), (0x5A, 0x5A, 0x101));
    pins.set_buttons(0x81);
    assert_eq!([OUT, IN, COUNT, 3].map(|o| pins.read(o)), [0x5A, 0x81, 0x01, 0]);
    pins.write(IN, 0xFF);
    assert_eq!((pins.leds(), pins.count), (0x5A, 0x101), "only OUT and LOG are writable");
    pins.write(LOG, 0x0F);
    pins.write(LOG, 0x3C);
    assert_eq!(pins.log, [0x33]);
}

#[test]
fn gpio_drives_outputs_and_reads_inputs() {
    let mut gpio = Gpio::default();
    gpio.write(gpio_contract::OUT, 0xA5);
    gpio.write(gpio_contract::IN, 0xFF);
    gpio.set_inputs(0x3C);
    assert_eq!(gpio.outputs(), 0xA5);
    assert_eq!([gpio_contract::OUT, gpio_contract::IN].map(|o| gpio.read(o)), [0xA5, 0x3C]);
}

#[test]
fn timer_counts_ticks() {
    let mut timer = Timer::default();
    for _ in 0..0x1_0203 {
        timer.tick();
    }
    assert_eq!([0, 1, 2, 3].map(|o| timer.read(o)), [0x03, 0x02, 0x01, 0], "least significant byte first");
    timer.write(timer_contract::COUNT + 2, 0xff);
    assert_eq!(timer.count, 0, "any write resets it");
}

#[test]
fn ram_stores_bytes() {
    let mut ram = Ram::default();
    ram.write(0x3FFF, 0xAB);
    assert_eq!((ram.read(0x3FFF), ram.read(0), ram.bytes.len()), (0xAB, 0, 0x4000));
}
