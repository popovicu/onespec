//! The shared test ISAs, loaded from their checked-in goldens.

use crate::spec::Isa;
use crate::system::{Device, State, StateKind, System};

/// A state register, as `reg(name, reset = reset)` makes one.
pub fn reg(name: &str, reset: u64) -> State {
    State { name: name.into(), kind: StateKind::Reg, bits: None, count: None, reset }
}

pub fn tiny() -> Isa {
    Isa::from_json(include_str!("../../testing/testdata/tiny.json")).unwrap()
}

pub fn wide() -> Isa {
    Isa::from_json(include_str!("../../testing/testdata/wide.json")).unwrap()
}

pub fn wide_system() -> System {
    System::from_json(include_str!("../../testing/testdata/wide_system.json")).unwrap()
}

pub fn pins() -> Device {
    Device::from_json(include_str!("../../testing/testdata/pins.json")).unwrap()
}
