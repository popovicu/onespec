//! A simple MMIO device in SystemVerilog: its `read`, `write`, and `tick`
//! semantics as combinational logic, run when the bus strobes it or an
//! instruction retires, and its state updated on the clock.
//!
//! Registers are `st_<name>`. Arrays are `ar_<name>`, each written through
//! one port (`_we`, `_addr`, `_data`), so a large memory is never copied.
//! Ports are `p_<name>`: inputs come in, and outputs are registers. A read
//! returns its byte on `rdata` within the cycle. A device with an
//! interrupt line drives it on `irq`, from its state.

use super::rust::{exact_uint, header};
use super::sv_expr::{Sv, lets};
use crate::flash::Arrays;
use crate::sem::ast::Place;
use crate::sem::parse::parse;
use crate::system::{Contract, Device, StateKind};
use std::fmt::Write;

/// Bits that hold an index below `count`.
fn index_bits(count: u64) -> u32 {
    (64 - (count.max(2) - 1).leading_zeros()).max(1)
}

/// `module <contract>_device (...);`: the bus, the tick, and the contract's
/// ports. Generated and hand-written devices both have exactly these.
pub fn module_header(c: &Contract) -> String {
    module_named(&format!("{}_device", c.name), c)
}

fn module_named(name: &str, c: &Contract) -> String {
    let mut ports = vec![
        "input  logic clk".to_string(),
        "input  logic reset".into(),
        "// The bus: a strobe for a byte read or written at offset.".into(),
        "input  logic read".into(),
        "input  logic write".into(),
        format!("input  logic [{}:0] offset", c.word_bits - 1),
        "input  logic [7:0] wdata".into(),
        "output logic [7:0] rdata".into(),
        "// High for the cycle an instruction retires.".into(),
        "input  logic tick".into(),
    ];
    for p in &c.ports {
        let t = format!("[{}:0]", p.bits - 1);
        let dir = if p.input { "input " } else { "output" };
        ports.push(format!("{dir} logic {t} p_{}", p.name));
    }
    if c.irq {
        ports.push("// High while the device asks for an interrupt.".into());
        ports.push("output logic irq".into());
    }
    format!("module {name} (\n{});\n", port_list(&ports))
}

/// Ports, one per line, with commas between; `//` lines are comments.
pub fn port_list(ports: &[String]) -> String {
    let n = ports.iter().filter(|p| !p.starts_with("//")).count();
    let (mut o, mut k) = (String::new(), 0);
    for p in ports {
        if p.starts_with("//") {
            writeln!(o, "    {p}").unwrap();
        } else {
            k += 1;
            writeln!(o, "    {p}{}", if k < n { "," } else { "" }).unwrap();
        }
    }
    o
}

/// A contract's package: its constants, for hand-written devices to import.
pub fn package(c: &Contract) -> Result<String, String> {
    exact_uint(c.word_bits, "device words")?;
    let mut o = header(&c.name, "contract, in SystemVerilog: its constants.").replace("//!", "//");
    writeln!(o, "package {}_contract;", c.name).unwrap();
    // A package is a library: not every device uses every constant.
    o += "    /* verilator lint_off UNUSEDPARAM */\n";
    writeln!(o, "    localparam int SIZE = {};", c.size).unwrap();
    for (n, v) in &c.consts {
        writeln!(o, "    localparam logic [{}:0] {n} = {}'h{v:x};", c.word_bits - 1, c.word_bits).unwrap();
    }
    o += "    /* verilator lint_on UNUSEDPARAM */\nendpackage\n";
    Ok(o)
}

/// Where a hand-written device starts: the module's ports, and how its
/// behaviour must match the contract's.
pub fn skeleton(c: &Contract) -> Result<String, String> {
    exact_uint(c.word_bits, "device words")?;
    let mut o = header(&c.name, "device skeleton: copy it and write the logic.").replace("//!", "//");
    o += "// read and write strobe a byte at offset, in the cycle it moves on the\n";
    o += "// bus; rdata answers a read within that cycle. tick is high for the\n";
    o += "// cycle an instruction retires. The behaviour must match the device's\n";
    o += "// Rust logic: the system's tests run both.\n\n";
    o += &module_header(c);
    writeln!(o, "    import {}_contract::*;\n\n    // The logic.\n\nendmodule", c.name).unwrap();
    Ok(o)
}

/// Whether every `w`-bit index is below `count`, so no element is out of
/// range (and `count` would not fit in `w` bits to compare with).
fn in_range(count: u64, w: u32) -> bool {
    w < 64 && count >= 1 << w
}

pub fn emit(d: &Device) -> Result<String, String> {
    flashed(d, &format!("{}_device", d.name), &Arrays::new())
}

/// The device as module `name`, its arrays starting out holding `image`.
pub fn flashed(d: &Device, name: &str, image: &Arrays) -> Result<String, String> {
    exact_uint(d.word_bits, "device words")?;
    let w = d.word_bits;
    let mut o = header(&d.name, "device, in SystemVerilog.").replace("//!", "//");
    o += &module_named(name, &d.contract());
    for s in &d.state {
        match s.kind {
            StateKind::Reg => writeln!(o, "    logic [{}:0] st_{n}, next_st_{n};", w - 1, n = s.name).unwrap(),
            StateKind::Array => {
                let (b, c) = (s.bits.unwrap(), s.count.unwrap());
                writeln!(o, "    logic [{}:0] ar_{n} [{c}];", b - 1, n = s.name).unwrap();
                writeln!(o, "    logic ar_{n}_we;\n    logic [{}:0] ar_{n}_addr;", index_bits(c) - 1, n = s.name)
                    .unwrap();
                writeln!(o, "    logic [{}:0] ar_{}_data;", b - 1, s.name).unwrap();
            }
        }
    }
    for p in d.ports.iter().filter(|p| !p.input) {
        writeln!(o, "    logic [{}:0] next_p_{};", p.bits - 1, p.name).unwrap();
    }
    let handlers = [("write", &d.write), ("read", &d.read), ("tick", &d.tick)];
    let mut temporaries = Vec::new();
    for (_, src) in handlers {
        lets(&parse(src).map_err(|e| e.msg)?, &mut temporaries);
    }
    for t in &temporaries {
        writeln!(o, "    logic [{}:0] l_{t};", w - 1).unwrap();
    }
    o += "    // Inputs a device's semantics may not use.\n    wire unused = &{1'b0, read, write, offset, wdata, tick};\n";
    o += &behaviour(d, &temporaries)?;
    o += &state(d, image);
    o += "endmodule\n";
    Ok(o)
}

/// The combinational block: what a write, a read, or a tick does now.
fn behaviour(d: &Device, temporaries: &[String]) -> Result<String, String> {
    let w = d.word_bits;
    let mut o = String::from("\n    always_comb begin\n        rdata = 8'h0;\n");
    for s in &d.state {
        match s.kind {
            StateKind::Reg => writeln!(o, "        next_st_{n} = st_{n};", n = s.name).unwrap(),
            StateKind::Array => {
                writeln!(o, "        {{ar_{n}_we, ar_{n}_addr, ar_{n}_data}} = '0;", n = s.name).unwrap()
            }
        }
    }
    for p in d.ports.iter().filter(|p| !p.input) {
        writeln!(o, "        next_p_{n} = p_{n};", n = p.name).unwrap();
    }
    for t in temporaries {
        writeln!(o, "        l_{t} = '0;").unwrap();
    }
    let name = |n: &str| {
        if n == "offset" {
            return Some("offset".to_string());
        }
        if n == "value" {
            return Some(format!("{w}'(wdata)"));
        }
        if let Some(v) = d.consts.get(n) {
            return Some(format!("{w}'h{v:x}"));
        }
        if d.state.iter().any(|s| s.name == n && s.kind == StateKind::Reg) {
            return Some(format!("st_{n}"));
        }
        let p = d.ports.iter().find(|p| p.name == n)?;
        Some(if p.bits == w { format!("p_{n}") } else { format!("{w}'(p_{n})") })
    };
    let element = |n: &str, i: &str| {
        let s = d.state.iter().find(|s| s.name == n).unwrap();
        let c = s.count.unwrap();
        let element = format!("{w}'(ar_{n}[{}'({i})])", index_bits(c));
        if in_range(c, w) { element } else { format!("({i} < {w}'d{c} ? {element} : {w}'h0)") }
    };
    let load = |_: u32, _: &str| unreachable!("device semantics have no memory");
    let request = |_: u32, _: &str| String::new();
    let sv = Sv { w, name: &name, load: &load, element: &element, request: &request };
    let assign = |sv: &Sv, place: &Place, value: String| match place {
        Place::Name(n, _) if n == "value" => format!("rdata = 8'({value});"),
        Place::Name(n, _) => match d.ports.iter().find(|p| &p.name == n) {
            Some(p) => format!("next_p_{n} = {}'({value});", p.bits),
            None => format!("next_st_{n} = {value};"),
        },
        Place::Index { name, index, .. } => {
            let s = d.state.iter().find(|s| &s.name == name).unwrap();
            let (c, i) = (s.count.unwrap(), sv.expr(index));
            let write = format!(
                "ar_{name}_we = 1'b1;\nar_{name}_addr = {}'({i});\nar_{name}_data = {}'({value});",
                index_bits(c),
                s.bits.unwrap()
            );
            if in_range(c, w) {
                write
            } else {
                format!("if ({i} < {w}'d{c}) begin\n    {}\nend", write.replace('\n', "\n    "))
            }
        }
        Place::Mem { .. } => unreachable!("device semantics have no memory"),
    };
    let mut lead = "if";
    for (strobe, src) in [("write", &d.write), ("read", &d.read), ("tick", &d.tick)] {
        let body = parse(src).map_err(|e| e.msg)?;
        if body.is_empty() {
            continue;
        }
        writeln!(o, "        {lead} ({strobe}) begin").unwrap();
        sv.block(&mut o, &body, 3, &assign);
        lead = "end else if";
    }
    if lead != "if" {
        o += "        end\n";
    }
    o += "    end\n";
    if !d.irq.trim().is_empty() {
        let line = sv.expr(&crate::sem::parse::parse_expr(&d.irq).map_err(|e| e.msg)?);
        writeln!(o, "    assign irq = {line} != {w}'h0;").unwrap();
    }
    Ok(o)
}

/// The clocked block: reset values, then the next state. Arrays are not
/// reset: they hold their contents from the start, as memory blocks do.
fn state(d: &Device, image: &Arrays) -> String {
    let w = d.word_bits;
    let mut initial = String::new();
    let mut reset = String::new();
    let mut update = String::new();
    for s in &d.state {
        match s.kind {
            StateKind::Reg => {
                writeln!(reset, "            st_{} <= {w}'h{:x};", s.name, s.reset).unwrap();
                writeln!(update, "            st_{n} <= next_st_{n};", n = s.name).unwrap();
            }
            StateKind::Array => {
                let c = s.count.unwrap();
                writeln!(initial, "        for (int k = 0; k < {c}; k++) ar_{}[k] = '0;", s.name).unwrap();
                for (i, v) in image.get(&s.name).into_iter().flatten() {
                    writeln!(initial, "        ar_{}[{i}] = {}'h{v:x};", s.name, s.bits.unwrap()).unwrap();
                }
                writeln!(update, "            if (ar_{n}_we) ar_{n}[ar_{n}_addr] <= ar_{n}_data;", n = s.name).unwrap();
            }
        }
    }
    for p in d.ports.iter().filter(|p| !p.input) {
        writeln!(reset, "            p_{} <= '0;", p.name).unwrap();
        writeln!(update, "            p_{n} <= next_p_{n};", n = p.name).unwrap();
    }
    if !initial.is_empty() {
        initial = format!("\n    initial begin\n{initial}    end\n");
    }
    format!(
        "{initial}\n    always_ff @(posedge clk) begin\n        if (reset) begin\n{reset}        end else begin\n{update}        end\n    end\n"
    )
}

#[cfg(test)]
mod tests {
    use crate::testing::pins;

    #[test]
    fn an_interrupt_line_is_an_output_driven_from_state() {
        let mut d = pins();
        assert!(!super::emit(&d).unwrap().contains("irq"));
        d.irq = "count & 1".into();
        let sv = super::emit(&d).unwrap();
        assert!(sv.contains("    // High while the device asks for an interrupt.\n    output logic irq\n"), "{sv}");
        assert!(sv.contains("    assign irq = (st_count & 16'h1) != 16'h0;\n"), "{sv}");
        assert!(super::skeleton(&d.contract()).unwrap().contains("    output logic irq\n"));
    }
}
