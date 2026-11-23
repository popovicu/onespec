//! Every rule that makes a system valid: its devices, and where they sit.
//! Like `check`, each rule reports all violations it finds.

use crate::check::{fits, is_identifier, is_reserved};
use crate::sem::check::{Context, Name};
use crate::sem::parse::parse;
use crate::system::{Contract, Device, DeviceInfo, StateKind, System};
use std::collections::BTreeMap;

pub fn check(system: &System) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    name(&mut errors, "system", &system.name);
    for (n, p) in system.devices.iter().enumerate() {
        name(&mut errors, "device instance", &p.name);
        if system.devices[..n].iter().any(|q| q.name == p.name) {
            errors.push(format!("device instance name {:?} is used more than once", p.name));
        }
    }
    check_crates(system, &mut errors);
    check_ports(system, &mut errors);
    check_map(system, &mut errors);
    check_symbols(system, &mut errors);
    if errors.is_empty() { Ok(()) } else { Err(errors) }
}

/// A system's hardware names each device's port `io_<instance>_<port>`, so
/// no two may make the same name.
fn check_ports(system: &System, errors: &mut Vec<String>) {
    let mut seen: Vec<(String, String)> = Vec::new();
    for p in &system.devices {
        for port in &p.contract().ports {
            let (joined, dotted) = (format!("{}_{}", p.name, port.name), format!("{}.{}", p.name, port.name));
            if let Some((_, other)) = seen.iter().find(|(j, _)| *j == joined) {
                errors.push(format!("ports {other} and {dotted} have the same name in hardware, io_{joined}"));
            }
            seen.push((joined, dotted));
        }
    }
}

/// The system's code names every crate it uses, so each name belongs to one
/// target: the ISA, the system, or a device's contract or logic. Devices
/// may share a contract or logic target; different targets may not share
/// a crate name.
fn check_crates(system: &System, errors: &mut Vec<String>) {
    let isa = system.isa.as_ref().expect("checked systems carry their ISA");
    let mut crates = vec![(&isa.name, "the ISA"), (&system.name, "the system")];
    for p in &system.devices {
        let c = p.crates.as_ref().expect("checked systems carry their crates");
        crates.push((&c.contract_crate, &c.contract_label));
        crates.push((&c.logic_crate, &c.logic_label));
    }
    for (n, (name, target)) in crates.iter().enumerate() {
        if let Some((_, first)) = crates[..n].iter().find(|(m, t)| m == name && t != target) {
            errors.push(format!("crate name {name} is built by both {first} and {target}"));
        }
    }
}

/// Fills in each placed device from what the system rule tells of it, by
/// instance name.
pub fn resolve(
    system: &mut System,
    devices: &BTreeMap<String, DeviceInfo>,
    read: &dyn Fn(&str) -> Result<String, String>,
) -> Result<(), String> {
    for p in &mut system.devices {
        let info = devices.get(&p.name).ok_or(format!("instance {}: no device given", p.name))?;
        p.contract = Some(Contract::from_json(&read(&info.contract)?)?);
        p.crates = Some(info.clone());
    }
    Ok(())
}

fn name(errors: &mut Vec<String>, what: &str, name: &str) {
    if !is_identifier(name) {
        errors.push(format!("{what} name {name:?} is not an identifier"));
    } else if is_reserved(name) {
        errors.push(format!("{what} name {name:?} is reserved"));
    }
}

fn native(bits: u32) -> bool {
    matches!(bits, 8 | 16 | 32 | 64)
}

/// A contract's names (constants, ports, and the `offset` and `value` its
/// device's semantics see) are distinct identifiers, and its sizes are sound.
pub fn check_contract(c: &Contract, errors: &mut Vec<String>) {
    let mut err = |m: String| errors.push(format!("device {}: {m}", c.name));
    if !is_identifier(&c.name) {
        err("its name is not an identifier".into());
    }
    if c.size == 0 {
        err("has a size of 0".into());
    } else if native(c.word_bits) && !fits(c.size - 1, c.word_bits) {
        err(format!("its offsets up to {:#x} do not fit in a {}-bit word", c.size - 1, c.word_bits));
    }
    if !native(c.word_bits) {
        err(format!("word_bits is {}; it must be 8, 16, 32, or 64", c.word_bits));
    }
    unique_names(c.consts.keys().chain(c.ports.iter().map(|p| &p.name)), &mut err);
    // Constants are named offsets, so they lie within the device (and so,
    // its offsets fitting a word, they fit a word too).
    for (n, &v) in &c.consts {
        if v >= c.size {
            err(format!("constant {n} = {v:#x} is not an offset within its {} bytes", c.size));
        }
    }
    for p in &c.ports {
        if !native(p.bits) || p.bits > c.word_bits {
            err(format!("port {} has {} bits; ports are 8, 16, 32, or 64 bits, at most a word", p.name, p.bits));
        }
    }
}

/// Each name is usable, and none repeats one before it or `offset`/`value`.
fn unique_names<'a>(names: impl Iterator<Item = &'a String>, err: &mut dyn FnMut(String)) {
    let mut seen = vec!["offset", "value"];
    for n in names {
        if !is_identifier(n) || is_reserved(n) {
            err(format!("{n:?} is not a usable name"));
        } else if seen.contains(&n.as_str()) {
            err(format!("name {n} is used more than once, or is reserved"));
        }
        seen.push(n);
    }
}

/// A simple MMIO device: its contract, its state, and (if those are sound)
/// its semantics.
pub fn check_simple_device(d: &Device) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    check_device(d, &mut errors);
    if errors.is_empty() {
        check_semantics(d, &mut errors);
    }
    if errors.is_empty() { Ok(()) } else { Err(errors) }
}

fn check_device(d: &Device, errors: &mut Vec<String>) {
    check_contract(&d.contract(), errors);
    let mut err = |m: String| errors.push(format!("device {}: {m}", d.name));
    // The contract's names were checked with it; state names must not
    // repeat them or each other.
    let mut taken: Vec<&str> = vec!["offset", "value"];
    taken.extend(d.consts.keys().map(|n| n.as_str()).chain(d.ports.iter().map(|p| p.name.as_str())));
    for s in &d.state {
        if !is_identifier(&s.name) || is_reserved(&s.name) {
            err(format!("{:?} is not a usable name", s.name));
        } else if taken.contains(&s.name.as_str()) {
            err(format!("name {} is used more than once, or is reserved", s.name));
        }
        taken.push(&s.name);
    }
    for s in &d.state {
        match (s.kind, s.bits, s.count) {
            (StateKind::Reg, None, None) if fits(s.reset, d.word_bits) => {}
            (StateKind::Reg, None, None) => {
                err(format!("register {} resets to {:#x}, more than a word", s.name, s.reset))
            }
            (StateKind::Array, Some(bits), Some(count))
                if native(bits) && bits <= d.word_bits && count > 0 && s.reset == 0 => {}
            _ => err(format!(
                "{} must be a register, or an array of 8, 16, 32, or 64-bit elements, at most a word",
                s.name
            )),
        }
    }
}

/// Which of a device's semantics.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Handler {
    Read,
    Write,
    Tick,
}

/// What a device's `read`, `write`, or `tick` semantics see: `tick` has
/// no `offset` or `value`.
pub fn context(d: &Device, handler: Handler) -> Context {
    let name = |n: &str, array: bool, read: Result<(), String>, write: Result<(), String>| Name {
        name: n.into(),
        array,
        read,
        write,
    };
    let value = if handler == Handler::Read {
        name("value", false, Err("value is what the read returns; it cannot be read".into()), Ok(()))
    } else {
        name("value", false, Ok(()), Err("value is the byte written; it cannot be assigned".into()))
    };
    let mut names = vec![name("offset", false, Ok(()), Err("offset cannot be assigned".into())), value];
    if handler == Handler::Tick {
        names.clear();
    }
    for c in d.consts.keys() {
        names.push(name(c, false, Ok(()), Err(format!("{c} is a constant and cannot be assigned"))));
    }
    for s in &d.state {
        names.push(name(&s.name, s.kind == StateKind::Array, Ok(()), Ok(())));
    }
    for p in &d.ports {
        let n = &p.name;
        names.push(match p.input {
            true => name(n, false, Ok(()), Err(format!("{n} is an input port and cannot be assigned"))),
            false => name(n, false, Err(format!("{n} is an output port and cannot be read")), Ok(())),
        });
    }
    let required = if handler == Handler::Read { vec!["value".into()] } else { vec![] };
    Context { word_bits: d.word_bits, names, required, memory: false, no_read_after_write: true }
}

fn check_semantics(d: &Device, errors: &mut Vec<String>) {
    for (what, src, handler) in
        [("read", &d.read, Handler::Read), ("write", &d.write, Handler::Write), ("tick", &d.tick, Handler::Tick)]
    {
        let found = match parse(src) {
            Err(e) => vec![e],
            Ok(body) => crate::sem::check::check(&context(d, handler), &body),
        };
        for e in found {
            errors.push(format!("device {}: {what}: {}", d.name, e.render(src)));
        }
    }
    if !d.irq.trim().is_empty() {
        let found = match crate::sem::parse::parse_expr(&d.irq) {
            Err(e) => vec![e],
            Ok(e) => crate::sem::check::check_expr(&context(d, Handler::Tick), &e),
        };
        for e in found {
            errors.push(format!("device {}: irq: {}", d.name, e.render(&d.irq)));
        }
    }
}

/// Every device lies within the ISA's address space, and no two overlap.
fn check_map(system: &System, errors: &mut Vec<String>) {
    let bits = system.isa.as_ref().expect("check-system adds the ISA").address_bits;
    let mut placed: Vec<_> = system.devices.iter().collect();
    placed.sort_by_key(|p| p.base);
    for p in &placed {
        if p.base as u128 + p.contract().size as u128 > 1u128 << bits {
            errors.push(format!("{} at {:#x} ends past the {bits}-bit address space", p.name, p.base));
        }
    }
    for pair in placed.windows(2) {
        if pair[0].base as u128 + pair[0].contract().size as u128 > pair[1].base as u128 {
            errors.push(format!("{} and {} overlap at {:#x}", pair[0].name, pair[1].name, pair[1].base));
        }
    }
}

/// The symbols programs get (`SERIAL` for an instance's base, `SERIAL_SIZE`
/// for its size, `SERIAL_DATA` for each of its constants) are unique.
fn check_symbols(system: &System, errors: &mut Vec<String>) {
    let mut seen: Vec<String> = Vec::new();
    for p in &system.devices {
        let base = p.name.to_uppercase();
        let names = [base.clone(), format!("{base}_SIZE")].into_iter();
        let consts: Vec<String> = p.contract().consts.keys().cloned().collect();
        let names = names.chain(consts.iter().map(|c| format!("{base}_{c}")));
        for symbol in names {
            if seen.contains(&symbol) {
                errors.push(format!("symbol {symbol} is defined more than once"));
            }
            seen.push(symbol);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{pins, wide_system};

    #[test]
    fn an_interrupt_line_is_an_expression_over_the_device() {
        let mut d = pins();
        assert!(!d.contract().irq);
        d.irq = "count >=u 0x200 | buttons".into();
        assert_eq!(check_simple_device(&d), Ok(()));
        assert!(d.contract().irq);
        d.irq = "offset".into();
        let errors = check_simple_device(&d).unwrap_err();
        assert!(errors[0].starts_with("device pins: irq: unknown name offset"), "{errors:?}");
    }

    fn expect(system: System, expected: &[&str]) {
        assert_eq!(check(&system).err().unwrap_or_default(), expected);
    }

    #[test]
    fn shared_test_system_is_valid() {
        expect(wide_system(), &[]);
    }

    #[test]
    fn devices_fit_the_address_space_without_overlapping() {
        let mut s = wide_system();
        s.devices[1].base = 0xFFF; // serial: one byte into mem's last byte
        s.devices[2].base = 0xFFFF_FFFE;
        expect(s, &["pins at 0xfffffffe ends past the 32-bit address space", "mem and serial overlap at 0xfff"]);
    }

    #[test]
    fn names_and_symbols_are_unique() {
        let mut s = wide_system();
        s.devices[1].name = "mem".into();
        s.devices[2].name = "mem_out".into();
        s.devices[2].contract.as_mut().unwrap().consts.clear();
        s.devices[0].contract.as_mut().unwrap().consts.insert("OUT".into(), 0);
        let errors = check(&s).unwrap_err();
        assert!(errors.contains(&"device instance name \"mem\" is used more than once".to_string()));
        assert!(errors.contains(&"symbol MEM is defined more than once".to_string()));
        assert!(errors.contains(&"symbol MEM_OUT is defined more than once".to_string()));
        let mut s = wide_system();
        s.devices[1].contract.as_mut().unwrap().consts.insert("SIZE".into(), 1);
        expect(s, &["symbol SERIAL_SIZE is defined more than once"]);
    }

    #[test]
    fn resolve_fills_in_each_placed_device() {
        let mut s = wide_system();
        let info = DeviceInfo {
            contract: "pins.json".into(),
            contract_crate: "c".into(),
            contract_label: "//p:c".into(),
            logic_crate: "l".into(),
            logic_label: "//p:l".into(),
        };
        let contract = serde_json::to_string(s.devices[2].contract()).unwrap();
        let read = |path: &str| if path == "pins.json" { Ok(contract.clone()) } else { Err(format!("no {path}")) };
        s.devices.truncate(3);
        s.devices.drain(..2);
        s.devices[0].contract = None;
        let pins = |info: DeviceInfo| BTreeMap::from([("pins".to_string(), info)]);
        resolve(&mut s, &pins(info.clone()), &read).unwrap();
        assert_eq!(s.devices[0].rust_paths(), ("l::Pins".into(), "c::Pins".into()));
        assert_eq!(s.devices[0].contract().name, "pins");
        assert_eq!(resolve(&mut s, &BTreeMap::new(), &read), Err("instance pins: no device given".into()));
        let elsewhere = DeviceInfo { contract: "gone.json".into(), ..info };
        assert_eq!(resolve(&mut s, &pins(elsewhere), &read), Err("no gone.json".into()));
    }

    /// `wide_system` with device `i`'s crates changed by `f`.
    fn with_crates(i: usize, f: impl Fn(&mut DeviceInfo)) -> System {
        let mut s = wide_system();
        f(s.devices[i].crates.as_mut().unwrap());
        s
    }

    #[test]
    fn ports_have_distinct_names_in_hardware() {
        // Instance pins with a port a_b, and pins_a with a port b.
        let mut s = wide_system();
        let ports = &mut s.devices[2].contract.as_mut().unwrap().ports;
        ports[0].name = "a_b".into();
        let mut port = ports[0].clone();
        port.name = "b".into();
        s.devices[1].name = "pins_a".into();
        s.devices[1].contract.as_mut().unwrap().ports.push(port);
        let errors = check(&s).unwrap_err();
        let want = "ports pins_a.b and pins.a_b have the same name in hardware, io_pins_a_b";
        assert!(errors.contains(&want.to_string()), "{errors:?}");
    }

    #[test]
    fn crate_names_belong_to_one_target() {
        // mem and bank share every target; that is fine.
        expect(wide_system(), &[]);
        let s = with_crates(3, |c| c.logic_crate = "pins_logic".into());
        expect(
            s,
            &[
                "crate name pins_logic is built by both //onespec/testing:pins_logic and //onespec/testing/uart:uart_logic",
            ],
        );
        let s = with_crates(0, |c| c.logic_crate = "wide".into());
        expect(s, &["crate name wide is built by both the ISA and //onespec/testing:ram_logic"]);
        let s = with_crates(1, |c| c.contract_crate = "wide_system".into());
        expect(s, &["crate name wide_system is built by both the system and //onespec/testing:console_contract"]);
        // Another device built from uart's contract and logic targets.
        let mut s = wide_system();
        s.devices[1].crates = s.devices[3].crates.clone();
        s.devices[1].contract = s.devices[3].contract.clone();
        expect(s, &[]);
    }

    /// Errors after replacing the pins device's read and write semantics.
    fn pins_errors(read: &str, write: &str) -> Vec<String> {
        let mut d = pins();
        d.read = read.into();
        d.write = write.into();
        check_simple_device(&d)
            .err()
            .unwrap_or_default()
            .iter()
            .map(|e| e.lines().next().unwrap().to_string())
            .collect()
    }

    /// Checks a simple device and expects exactly `expected` errors.
    fn expect_device(d: Device, expected: &[&str]) {
        assert_eq!(check_simple_device(&d).err().unwrap_or_default(), expected);
    }

    #[test]
    fn tick_semantics_see_no_offset_or_value() {
        let tick = |src: &str| {
            let mut d = pins();
            d.tick = src.into();
            let errors = check_simple_device(&d).err().unwrap_or_default();
            errors.iter().map(|e| e.lines().next().unwrap().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(tick("count <- count + 1; leds <- buttons"), Vec::<String>::new());
        assert_eq!(tick("out <- offset"), ["device pins: tick: unknown name offset"]);
        assert_eq!(tick("value <- 1"), ["device pins: tick: unknown name value"]);
    }

    #[test]
    fn device_semantics() {
        assert_eq!(pins_errors("value <- out", "out <- value"), Vec::<String>::new());
        assert_eq!(pins_errors("out <- 1", ""), ["device pins: read: value is not assigned on every path"]);
        assert_eq!(pins_errors("value <- leds", ""), ["device pins: read: leds is an output port and cannot be read"]);
        assert_eq!(
            pins_errors("value <- 0", "OUT <- 1"),
            ["device pins: write: OUT is a constant and cannot be assigned"]
        );
        assert_eq!(
            pins_errors("value <- 0", "buttons <- 1"),
            ["device pins: write: buttons is an input port and cannot be assigned"]
        );
        assert_eq!(
            pins_errors("value <- 0", "value <- 1"),
            ["device pins: write: value is the byte written; it cannot be assigned"]
        );
        assert_eq!(
            pins_errors("value <- 0", "out <- 1; count <- out"),
            ["device pins: write: out is read after it was assigned"]
        );
        assert_eq!(pins_errors("value <- mem8[0]", ""), ["device pins: read: memory cannot be used here"]);
        assert_eq!(pins_errors("value <- 0x10000", ""), ["device pins: read: 0x10000 does not fit in a 16-bit word"]);
    }

    #[test]
    fn offsets_fit_in_a_device_word() {
        let mut d = pins(); // 16-bit words
        d.size = 0x1_0001;
        expect_device(d, &["device pins: its offsets up to 0x10000 do not fit in a 16-bit word"]);
    }

    #[test]
    fn device_shape() {
        let mut d = pins(); // 16-bit words, 4 bytes
        d.consts.insert("value".into(), 1);
        d.consts.insert("BIG".into(), 4);
        d.state[1].reset = 0x1_0000;
        d.state[2].bits = Some(32);
        d.ports[0].bits = 32;
        expect_device(
            d,
            &[
                "device pins: name value is used more than once, or is reserved",
                "device pins: constant BIG = 0x4 is not an offset within its 4 bytes",
                "device pins: port leds has 32 bits; ports are 8, 16, 32, or 64 bits, at most a word",
                "device pins: register count resets to 0x10000, more than a word",
                "device pins: log must be a register, or an array of 8, 16, 32, or 64-bit elements, at most a word",
            ],
        );
    }

    #[test]
    fn contracts_alone() {
        let contract = pins().contract();
        let mut errors = Vec::new();
        check_contract(&contract, &mut errors);
        assert_eq!(errors, Vec::<String>::new());
        let mut c = contract.clone();
        c.consts.insert("OUT2".into(), 9);
        c.ports[0].name = "IN".into();
        c.ports[0].bits = 16;
        check_contract(&c, &mut errors);
        assert_eq!(
            errors,
            [
                "device pins: name IN is used more than once, or is reserved",
                "device pins: constant OUT2 = 0x9 is not an offset within its 4 bytes",
            ]
        );
    }

    #[test]
    fn simple_devices_alone() {
        let mut d = pins();
        assert_eq!(check_simple_device(&d), Ok(()));
        d.state[0].name = "leds".into();
        assert_eq!(
            check_simple_device(&d),
            Err(vec!["device pins: name leds is used more than once, or is reserved".into()])
        );
        let mut d = pins();
        d.read = "value <- nope".into();
        assert!(check_simple_device(&d).unwrap_err()[0].starts_with("device pins: read: unknown name nope"));
    }

    #[test]
    fn devices_have_a_size() {
        let mut d = pins();
        d.size = 0;
        assert_eq!(check_simple_device(&d).unwrap_err()[0], "device pins: has a size of 0");
    }
}
