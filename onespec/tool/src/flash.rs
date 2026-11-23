//! Flashing: what a system's memories hold once a program is in them, so
//! the hardware can start out that way. The program is written over the bus
//! from address 0, as the simulator loads it, by running each device's own
//! write semantics; what it leaves in the devices' arrays is the image.

use crate::sem::ast::{BinOp, Expr, Place, Stmt, UnOp};
use crate::sem::parse::parse;
use crate::system::{Device, StateKind, System};
use std::collections::BTreeMap;

/// For each device instance the program reaches, the elements it sets.
pub type Image = BTreeMap<String, Arrays>;

/// Array name to the (index, value) of each element set, in index order,
/// zero elements left out.
pub type Arrays = BTreeMap<String, Vec<(u64, u64)>>;

/// The image of `program` on `system`, whose instances' specs are in
/// `devices` (None for a device whose logic is hand-written). Fails when
/// the program reaches a hand-written device, or changes anything but an
/// array, which hardware cannot start out holding.
pub fn image(system: &System, devices: &BTreeMap<String, Option<Device>>, program: &[u8]) -> Result<Image, String> {
    let mut states = BTreeMap::new();
    let a = system.isa.as_ref().expect("checked systems carry their ISA").address_bits;
    for (addr, &byte) in program.iter().enumerate() {
        // Addresses wrap, as they do loading.
        let addr = mask(addr as u64, a);
        let Some(p) = system.devices.iter().find(|p| addr.wrapping_sub(p.base) < p.contract().size) else {
            continue;
        };
        let Some(d) = devices.get(&p.name).and_then(|d| d.as_ref()) else {
            return Err(format!("the program reaches {} at {addr:#x}, whose logic is hand-written", p.name));
        };
        let state = states.entry(p.name.clone()).or_insert_with(|| Run::new(d));
        let body = parse(&d.write).map_err(|e| e.msg)?;
        state.block(&body, addr - p.base, byte as u64, &mut BTreeMap::new());
    }
    let mut image = Image::new();
    for (name, run) in states {
        let fresh = Run::new(run.d);
        if let Some(changed) = run.scalars.iter().find(|(n, v)| fresh.scalars[*n] != **v) {
            return Err(format!("the program changes {name}.{}, which only memories can start out holding", changed.0));
        }
        let arrays = run.arrays.iter().map(|(a, elements)| {
            let set = elements.iter().enumerate().filter(|(_, v)| **v != 0);
            (a.clone(), set.map(|(i, v)| (i as u64, *v)).collect())
        });
        image.insert(name, arrays.collect());
    }
    Ok(image)
}

/// A device's state while the program is written to it.
struct Run<'a> {
    d: &'a Device,
    /// Registers and ports.
    scalars: BTreeMap<String, u64>,
    arrays: BTreeMap<String, Vec<u64>>,
}

/// The low `bits` bits.
fn mask(v: u64, bits: u32) -> u64 {
    if bits >= 64 { v } else { v & ((1 << bits) - 1) }
}

/// The low `bits` bits of `v`, sign-extended.
fn sext(v: u64, bits: u32) -> i64 {
    ((v << (64 - bits)) as i64) >> (64 - bits)
}

impl<'a> Run<'a> {
    fn new(d: &'a Device) -> Run<'a> {
        let mut scalars = BTreeMap::new();
        let mut arrays = BTreeMap::new();
        for s in &d.state {
            if s.kind == StateKind::Reg {
                scalars.insert(s.name.clone(), s.reset);
            } else {
                arrays.insert(s.name.clone(), vec![0; s.count.unwrap() as usize]);
            }
        }
        for p in &d.ports {
            scalars.insert(p.name.clone(), 0);
        }
        Run { d, scalars, arrays }
    }

    fn block(&mut self, body: &[Stmt], offset: u64, value: u64, lets: &mut BTreeMap<String, u64>) {
        let w = self.d.word_bits;
        for s in body {
            match s {
                Stmt::Let { name, value: e, .. } => {
                    let v = self.expr(e, offset, value, lets);
                    lets.insert(name.clone(), v);
                }
                Stmt::Assign { place: Place::Name(n, _), value: e } => {
                    let v = self.expr(e, offset, value, lets);
                    let bits = self.d.ports.iter().find(|p| &p.name == n).map_or(w, |p| p.bits);
                    self.scalars.insert(n.clone(), mask(v, bits));
                }
                Stmt::Assign { place: Place::Index { name, index, .. }, value: e } => {
                    let (i, v) = (self.expr(index, offset, value, lets), self.expr(e, offset, value, lets));
                    let bits = self.d.state.iter().find(|s| &s.name == name).unwrap().bits.unwrap();
                    if let Some(element) = self.arrays.get_mut(name).unwrap().get_mut(i as usize) {
                        *element = mask(v, bits);
                    }
                }
                Stmt::Assign { place: Place::Mem { .. }, .. } => unreachable!("device semantics have no memory"),
                Stmt::If { cond, then, els } => {
                    let taken = if self.expr(cond, offset, value, lets) != 0 { then } else { els };
                    self.block(taken, offset, value, lets);
                }
            }
        }
    }

    /// A device word, as the generated logic computes it.
    fn expr(&self, e: &Expr, offset: u64, value: u64, lets: &BTreeMap<String, u64>) -> u64 {
        let w = self.d.word_bits;
        let x = |e: &Expr| self.expr(e, offset, value, lets);
        let v = match e {
            Expr::Int(n, _) => *n,
            Expr::Name(n, _) => match n.as_str() {
                "offset" => offset,
                "value" => value,
                _ => *lets.get(n).or(self.d.consts.get(n)).or(self.scalars.get(n)).expect("names were checked"),
            },
            Expr::Index { name, index, .. } => *self.arrays[name].get(x(index) as usize).unwrap_or(&0),
            Expr::Unary(UnOp::Neg, a) => x(a).wrapping_neg(),
            Expr::Unary(UnOp::Not, a) => !x(a),
            Expr::Cond(c, a, b) => x(if x(c) != 0 { a } else { b }),
            Expr::Binary(op, a, b) => {
                let (a, b) = (x(a), x(b));
                let (sa, sb) = (sext(a, w), sext(b, w));
                match op {
                    BinOp::Add => a.wrapping_add(b),
                    BinOp::Sub => a.wrapping_sub(b),
                    BinOp::And => a & b,
                    BinOp::Or => a | b,
                    BinOp::Xor => a ^ b,
                    BinOp::Shl => {
                        if b >= w as u64 {
                            0
                        } else {
                            a << b
                        }
                    }
                    BinOp::ShrU => {
                        if b >= w as u64 {
                            0
                        } else {
                            a >> b
                        }
                    }
                    BinOp::ShrS => (sa >> b.min(w as u64 - 1)) as u64,
                    BinOp::Eq => (a == b) as u64,
                    BinOp::Ne => (a != b) as u64,
                    BinOp::LtS => (sa < sb) as u64,
                    BinOp::LtU => (a < b) as u64,
                    BinOp::LeS => (sa <= sb) as u64,
                    BinOp::LeU => (a <= b) as u64,
                    BinOp::GtS => (sa > sb) as u64,
                    BinOp::GtU => (a > b) as u64,
                    BinOp::GeS => (sa >= sb) as u64,
                    BinOp::GeU => (a >= b) as u64,
                }
            }
            Expr::Mem { .. } => unreachable!("device semantics have no memory"),
        };
        mask(v, w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{pins, wide_system};

    /// Wide's system, with `mem`, at address 0, implemented by `write`.
    fn flash(write: Option<&str>, program: &[u8]) -> Result<Image, String> {
        flash_on(&wide_system(), write, program)
    }

    fn flash_on(system: &System, write: Option<&str>, program: &[u8]) -> Result<Image, String> {
        let device = write.map(|write| {
            let mut d = pins();
            let (bits, count) = (Some(8), Some(4));
            d.state =
                vec![crate::system::State { name: "bytes".into(), kind: StateKind::Array, bits, count, reset: 0 }];
            d.write = write.into();
            d
        });
        image(system, &BTreeMap::from([("mem".to_string(), device)]), program)
    }

    fn bytes(elements: &[(u64, u64)]) -> Image {
        BTreeMap::from([("mem".into(), BTreeMap::from([("bytes".into(), elements.to_vec())]))])
    }

    #[test]
    fn memory_holds_the_program() {
        assert_eq!(flash(Some("bytes[offset] <- value"), &[0x12, 0, 0x34]), Ok(bytes(&[(0, 0x12), (2, 0x34)])));
    }

    #[test]
    /// 0xFF + 1 is cut to the element's 8 bits, so it leaves 0.
    fn bytes_land_where_the_device_puts_them() {
        let write = Some("bytes[offset ^ 1] <- value + 1");
        assert_eq!(flash(write, &[1, 2, 0xFF, 3]), Ok(bytes(&[(0, 3), (1, 2), (2, 4)])));
    }

    #[test]
    fn bytes_out_of_range_are_dropped() {
        assert_eq!(flash(Some("bytes[offset - 2] <- value"), &[7, 8, 9]), Ok(bytes(&[(0, 9)])));
    }

    /// With 8-bit addresses, byte 256 lands on byte 0, as loading puts it.
    #[test]
    fn addresses_wrap() {
        let mut system = wide_system();
        system.isa.as_mut().unwrap().address_bits = 8;
        let mut program = vec![0; 257];
        (program[0], program[256]) = (0x11, 0x22);
        assert_eq!(flash_on(&system, Some("bytes[offset] <- value"), &program), Ok(bytes(&[(0, 0x22)])));
    }

    #[test]
    fn hand_written_devices_cannot_be_flashed() {
        let error = flash(None, &[1]).unwrap_err();
        assert!(error.contains("mem at 0x0, whose logic is hand-written"), "{error}");
    }

    #[test]
    fn only_memories_can_be_flashed() {
        let mut system = wide_system();
        system.devices.retain(|p| p.name == "pins");
        system.devices[0].base = 0;
        let error = image(&system, &BTreeMap::from([("pins".to_string(), Some(pins()))]), &[5]).unwrap_err();
        assert_eq!(error, "the program changes pins.count, which only memories can start out holding");
    }
}
