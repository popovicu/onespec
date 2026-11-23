//! A system as the tool sees it: devices placed on an ISA's bus. A direct
//! mirror of the JSON written by `onespec/spec.bzl`; `onespec check-system`
//! adds the checked ISA, so a checked system is self-contained.

use crate::spec::Isa;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct System {
    pub name: String,
    pub doc: String,
    pub devices: Vec<Placed>,
    /// The ISA whose bus this is; filled in by `onespec check-system`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isa: Option<Isa>,
}

/// A device at an address. `device` is the device target's label;
/// `onespec check-system` fills in the rest from the device's provider.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Placed {
    pub base: u64,
    pub name: String,
    pub device: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<Contract>,
    /// The device's contract and logic, as the system rule tells of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crates: Option<DeviceInfo>,
}

/// What a system rule tells `onespec check-system` about the device of one
/// instance.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceInfo {
    /// Path of the checked contract.
    pub contract: String,
    /// The crates of the contract and the logic, and the targets that
    /// build them.
    pub contract_crate: String,
    pub contract_label: String,
    pub logic_crate: String,
    pub logic_label: String,
}

/// What the bus and programs see of a memory-mapped device: everything but
/// its behaviour.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Contract {
    pub name: String,
    pub doc: String,
    /// Bytes of address space.
    pub size: u64,
    pub word_bits: u32,
    pub consts: BTreeMap<String, u64>,
    pub ports: Vec<Port>,
    /// Whether the device has an interrupt line.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub irq: bool,
}

/// A simple MMIO device: a contract and its behaviour, all in the spec.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Device {
    pub name: String,
    pub doc: String,
    /// Bytes of address space.
    pub size: u64,
    pub word_bits: u32,
    pub consts: BTreeMap<String, u64>,
    pub state: Vec<State>,
    pub ports: Vec<Port>,
    /// Semantics of a byte read and of a byte write.
    pub read: String,
    pub write: String,
    /// Semantics of an instruction's passing; empty for none.
    #[serde(default)]
    pub tick: String,
    /// The interrupt line, an expression; empty for none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub irq: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub name: String,
    pub kind: StateKind,
    /// Element width of an array; a register is one device word.
    pub bits: Option<u32>,
    /// Elements of an array.
    pub count: Option<u64>,
    pub reset: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StateKind {
    Reg,
    Array,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Port {
    pub name: String,
    pub bits: u32,
    pub input: bool,
}

impl Contract {
    pub fn from_json(text: &str) -> Result<Contract, String> {
        serde_json::from_str(text).map_err(|e| format!("malformed contract: {e}"))
    }
}

impl Device {
    pub fn from_json(text: &str) -> Result<Device, String> {
        serde_json::from_str(text).map_err(|e| format!("malformed device: {e}"))
    }

    /// The device's contract: everything but its behaviour.
    pub fn contract(&self) -> Contract {
        let (name, doc, size, word_bits) = (self.name.clone(), self.doc.clone(), self.size, self.word_bits);
        let (consts, ports, irq) = (self.consts.clone(), self.ports.clone(), !self.irq.trim().is_empty());
        Contract { name, doc, size, word_bits, consts, ports, irq }
    }
}

impl Placed {
    /// What the bus and programs see of the device.
    pub fn contract(&self) -> &Contract {
        self.contract.as_ref().expect("checked systems carry contracts")
    }

    /// The Rust path of the device's type, and of the trait it implements.
    pub fn rust_paths(&self) -> (String, String) {
        let ty = crate::emit::rust::pascal(&self.contract().name);
        let c = self.crates.as_ref().expect("checked systems carry their crates");
        (format!("{}::{ty}", c.logic_crate), format!("{}::{ty}", c.contract_crate))
    }
}

impl System {
    pub fn from_json(text: &str) -> Result<System, String> {
        serde_json::from_str(text).map_err(|e| format!("malformed system: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::wide_system;

    #[test]
    fn loads_the_shared_test_system() {
        let s = wide_system();
        let names: Vec<&str> = s.devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["mem", "serial", "pins", "uart", "gpio", "timer", "core", "bank"]);
        assert_eq!(s.isa.unwrap().name, "wide");
        assert_eq!(s.devices[2].contract().consts["OUT"], 0);
        assert_eq!(s.devices[3].rust_paths(), ("uart_logic::Uart".into(), "uart_contract::Uart".into()));
    }
}
