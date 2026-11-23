//! The `sim` module: the `Sim` interface every simulator of the ISA
//! implements, and `Reference`, the generated simulator other
//! implementations are checked against.

use super::rust::{exact_uint, header};
use crate::spec::Isa;

pub fn emit(isa: &Isa) -> Result<String, String> {
    super::rust::check_names(isa)?;
    let a = exact_uint(isa.address_bits, "addresses")?;
    let mut o = header(&isa.name, "simulators: the `Sim` interface and the reference simulator.");
    o += &TEMPLATE.replace("ISA", &isa.name).replace("ADDR", a);
    Ok(o)
}

/// ISA and ADDR are filled in.
const TEMPLATE: &str = r#"use crate::execute::Fault;
use crate::machine::{Bus, Machine};
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

/// A simulator of `ISA`. Any implementation can be checked against
/// `Reference` through this interface; see the `conformance` module.
pub trait Sim {
    /// Starts over: every register and `pc` as in `Machine::new()`, memory
    /// all zero except `program`, loaded at address 0.
    fn load(&mut self, program: &[u8]);
    /// Replaces every register and `pc`.
    fn set_state(&mut self, state: &Machine);
    /// Executes one instruction, or takes an interrupt (which only a
    /// system, whose devices can ask for one, does).
    fn step(&mut self) -> Result<(), Fault>;
    /// Every register and `pc`.
    fn state(&self) -> Machine;
    /// One byte of memory.
    fn read(&mut self, addr: ADDR) -> u8;
    /// Every byte the last `step` wrote over the bus, with its address, in
    /// the order written.
    fn writes(&self) -> Vec<(ADDR, u8)>;
}

/// A bus that passes everything on to `bus`, and records every read in
/// `reads` and every write in `writes`.
pub struct Recording<'a, B: Bus> {
    pub bus: &'a mut B,
    pub reads: Vec<ADDR>,
    pub writes: Vec<(ADDR, u8)>,
}

impl<'a, B: Bus> Recording<'a, B> {
    pub fn new(bus: &'a mut B) -> Recording<'a, B> {
        Recording { bus, reads: Vec::new(), writes: Vec::new() }
    }
}

impl<B: Bus> Bus for Recording<'_, B> {
    fn read(&mut self, addr: ADDR) -> u8 {
        self.reads.push(addr);
        self.bus.read(addr)
    }
    fn write(&mut self, addr: ADDR, value: u8) {
        self.writes.push((addr, value));
        self.bus.write(addr, value);
    }
}

/// Memory as a map from address to byte; bytes not in the map are zero.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Memory(pub BTreeMap<ADDR, u8>);

impl Bus for Memory {
    fn read(&mut self, addr: ADDR) -> u8 {
        self.0.get(&addr).copied().unwrap_or(0)
    }
    fn write(&mut self, addr: ADDR, value: u8) {
        self.0.insert(addr, value);
    }
}

/// The reference simulator: the generated `Machine` on a `Memory`.
#[derive(Debug, Clone, Default)]
pub struct Reference {
    pub machine: Machine,
    pub memory: Memory,
    writes: Vec<(ADDR, u8)>,
}

impl Reference {
    pub fn new() -> Reference {
        Reference::default()
    }
}

impl Sim for Reference {
    fn load(&mut self, program: &[u8]) {
        *self = Reference::new();
        for (i, &byte) in program.iter().enumerate() {
            self.memory.write(i as ADDR, byte);
        }
    }
    fn set_state(&mut self, state: &Machine) {
        self.machine = state.clone();
    }
    fn step(&mut self) -> Result<(), Fault> {
        let mut bus = Recording::new(&mut self.memory);
        let result = self.machine.step(&mut bus).map(|_| ());
        self.writes = bus.writes;
        result
    }
    fn state(&self) -> Machine {
        self.machine.clone()
    }
    fn read(&mut self, addr: ADDR) -> u8 {
        self.memory.read(addr)
    }
    fn writes(&self) -> Vec<(ADDR, u8)> {
        self.writes.clone()
    }
}
"#;
