//! A system's reference document: its address map, then each device's
//! contract: its named addresses and its ports.

use crate::system::System;
use std::fmt::Write;

pub fn emit(system: &System) -> Result<String, String> {
    let isa = system.isa.as_ref().expect("checked systems carry their ISA");
    let digits = isa.address_bits.div_ceil(4) as usize;
    let addr = |a: u64| format!("`{a:#0w$x}`", w = digits + 2);
    let mut o = format!("# {}\n\n", system.name);
    if !system.doc.is_empty() {
        o += &format!("{}\n\n", system.doc);
    }
    writeln!(o, "Devices on the bus of the `{}` ISA.\n\n## Address map\n", isa.name).unwrap();
    o += "| Device | Kind | From | To | Size |\n| --- | --- | --- | --- | --- |\n";
    let mut placed: Vec<_> = system.devices.iter().collect();
    placed.sort_by_key(|p| p.base);
    for p in &placed {
        let (name, c) = (&p.name, p.contract());
        let to = addr(p.base + (c.size - 1));
        writeln!(o, "| [`{name}`](#{name}) | {} | {} | {to} | {} bytes |", c.name, addr(p.base), c.size).unwrap();
    }
    o += "\nAddresses no device answers read as 0 and ignore writes.\n\n## Devices\n";
    for p in &placed {
        let c = p.contract();
        let about = format!("A `{}` at {}, {} bytes. {}", c.name, addr(p.base), c.size, c.doc);
        writeln!(o, "\n### {}\n\n{}\n", p.name, about.trim_end()).unwrap();
        let symbol = p.name.to_uppercase();
        o += "| Address | Symbol |\n| --- | --- |\n";
        writeln!(o, "| {} | `{symbol}` |", addr(p.base)).unwrap();
        for (n, v) in &c.consts {
            writeln!(o, "| {} | `{symbol}_{n}` |", addr(p.base + v)).unwrap();
        }
        if !c.ports.is_empty() {
            o += "\n| Port | What |\n| --- | --- |\n";
        }
        for port in &c.ports {
            let direction = if port.input { "input" } else { "output" };
            writeln!(o, "| `{}` | {direction}, {} bits |", port.name, port.bits).unwrap();
        }
    }
    Ok(o)
}
