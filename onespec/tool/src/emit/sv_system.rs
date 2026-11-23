//! A system's top module in SystemVerilog: the ISA's core and each device,
//! with an address decoder from the system's map. Devices tick when an
//! instruction retires. While `load` is high the core is held in reset and
//! `load_addr`/`load_data` write the bus instead, so a testbench loads a
//! program over the bus, as simulation does. Each device's ports come out
//! as `io_<instance>_<port>`; inside, device `<instance>` is
//! `dev_<instance>`, with `sel_<instance>`, `rdata_<instance>`, and its
//! interrupt line `irq_<instance>`, so no name in a spec clashes with the
//! top's own. The lines, ORed, are the core's `irq`.
//!
//! A flashed top has no load port: its memories start out holding the
//! program, each flashed instance `<instance>` a module of its own,
//! `Flashed_<instance>`, holding its part of the image: spec names are
//! lower case, so it is no other module's name.

use super::rust::{exact_uint, header};
use crate::system::System;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

pub fn emit(system: &System) -> Result<String, String> {
    top(system, None)
}

/// The top of a system whose `flashed` instances hold a program.
pub fn flashed(system: &System, flashed: &BTreeSet<String>) -> Result<String, String> {
    top(system, Some(flashed))
}

fn top(system: &System, flashed: Option<&BTreeSet<String>>) -> Result<String, String> {
    let isa = system.isa.as_ref().expect("checked systems carry their ISA");
    exact_uint(isa.word_bits, "words")?;
    let (a, w) = (isa.address_bits, isa.word_bits);
    let mut o = header(&system.name, "system: the core and its devices, in SystemVerilog.").replace("//!", "//");
    let mut ports = vec!["input  logic clk".to_string(), "input  logic reset".into()];
    if flashed.is_none() {
        ports.push("// Writes the bus while high, the core held in reset.".into());
        ports.push("input  logic load".into());
        ports.push(format!("input  logic [{}:0] load_addr", a - 1));
        ports.push("input  logic [7:0] load_data".into());
    }
    ports.extend([
        "// The core's, for testbenches.".into(),
        "output logic retire".into(),
        "output logic entered".into(),
        format!("output logic [{}:0] retired_pc", a - 1),
        format!("output logic [{}:0] pc_now", a - 1),
        "output logic fault".into(),
        "// The core's bus writes, for testbenches.".into(),
        "output logic core_write".into(),
        format!("output logic [{}:0] core_addr", a - 1),
        "output logic [7:0] core_wdata".into(),
        "input  logic [7:0] debug_sel".into(),
        format!("output logic [{}:0] debug_value", w - 1),
        "input  logic debug_we".into(),
        format!("input  logic [{}:0] debug_wdata", w - 1),
    ]);
    for p in &system.devices {
        for port in &p.contract().ports {
            let t = format!("[{}:0]", port.bits - 1);
            let (dir, n) = (if port.input { "input " } else { "output" }, format!("io_{}_{}", p.name, port.name));
            ports.push(format!("{dir} logic {t} {n}"));
        }
    }
    writeln!(o, "module {}_top (", system.name).unwrap();
    o += &super::sv_device::port_list(&ports);
    writeln!(
        o,
        ");
    logic [{am}:0] bus_addr;
    logic bus_read, bus_write, core_read;
    logic [7:0] bus_wdata, bus_rdata;
    logic core_irq;

    {isa}_core core (
        .clk(clk),
        .reset({reset}),
        .bus_addr(core_addr),
        .bus_read(core_read),
        .bus_write(core_write),
        .bus_wdata(core_wdata),
        .bus_rdata(bus_rdata),
        .retire(retire),
        .retired_pc(retired_pc),
        .pc_now(pc_now),
        .fault(fault),
        .irq(core_irq),
        .entered(entered),
        .debug_sel(debug_sel),
        .debug_value(debug_value),
        .debug_we(debug_we),
        .debug_wdata(debug_wdata)
    );
{bus}",
        am = a - 1,
        isa = isa.name,
        reset = if flashed.is_some() { "reset" } else { "reset || load" },
        bus = if flashed.is_some() { FLASHED_BUS } else { LOADED_BUS },
    )
    .unwrap();
    let mut answer = String::new();
    let mut lines = Vec::new();
    for p in &system.devices {
        let c = p.contract();
        let (n, base) = (&p.name, p.base);
        // Bytes from the device's base, which wrap like addresses.
        let sel = if c.size as u128 >= 1u128 << a {
            "1'b1".to_string()
        } else {
            format!("{a}'(bus_addr - {a}'h{base:x}) < {a}'h{:x}", c.size)
        };
        writeln!(o, "\n    // {n}, at {base:#x}.\n    wire sel_{n} = {sel};\n    logic [7:0] rdata_{n};").unwrap();
        if c.irq {
            writeln!(o, "    logic irq_{n};").unwrap();
        }
        let module =
            if flashed.is_some_and(|f| f.contains(n)) { flashed_module(n) } else { format!("{}_device", c.name) };
        writeln!(o, "    {module} dev_{n} (").unwrap();
        let mut conn = vec![
            ".clk(clk)".to_string(),
            ".reset(reset)".into(),
            format!(".read(bus_read && sel_{n})"),
            format!(".write(bus_write && sel_{n})"),
            format!(".offset({}'(bus_addr - {a}'h{base:x}))", c.word_bits),
            ".wdata(bus_wdata)".into(),
            format!(".rdata(rdata_{n})"),
            ".tick(retire)".into(),
        ];
        for port in &c.ports {
            conn.push(format!(".p_{p}(io_{n}_{p})", p = port.name));
        }
        if c.irq {
            conn.push(format!(".irq(irq_{n})"));
            lines.push(format!("irq_{n}"));
        }
        writeln!(o, "        {}\n    );", conn.join(",\n        ")).unwrap();
        write!(answer, "sel_{n} ? rdata_{n} : ").unwrap();
    }
    let irq = if lines.is_empty() { "1'b0".to_string() } else { lines.join(" | ") };
    writeln!(o, "\n    // Any device's line asks for an interrupt.\n    assign core_irq = {irq};").unwrap();
    writeln!(o, "\n    // Addresses no device answers read as 0.\n    assign bus_rdata = {answer}8'h0;\nendmodule")
        .unwrap();
    Ok(o)
}

const LOADED_BUS: &str = "
    // While loading, the loader has the bus.
    assign bus_addr = load ? load_addr : core_addr;
    assign bus_read = !load && core_read;
    assign bus_write = load || core_write;
    assign bus_wdata = load ? load_data : core_wdata;";

const FLASHED_BUS: &str = "
    assign bus_addr = core_addr;
    assign bus_read = core_read;
    assign bus_write = core_write;
    assign bus_wdata = core_wdata;";

/// The module of flashed instance `n`.
fn flashed_module(n: &str) -> String {
    format!("Flashed_{n}")
}

/// What a flashed system is built from, for one device instance: its spec
/// (None when its logic is hand-written), and its SystemVerilog files'
/// paths and text.
pub struct Part {
    pub spec: Option<crate::system::Device>,
    pub rtl: Vec<(String, String)>,
}

/// A whole system holding `program`, in one file: the files of the devices
/// it does not reach, each once, the ISA's `core`, then the flashed devices
/// and the top.
pub fn flashed_file(
    system: &System,
    parts: &BTreeMap<String, Part>,
    core: &str,
    program: &[u8],
) -> Result<String, String> {
    let specs = parts.iter().map(|(n, p)| (n.clone(), p.spec.clone())).collect();
    let image = crate::flash::image(system, &specs, program)?;
    // One file holds every package and module.
    let mut o = String::from("/* verilator lint_off DECLFILENAME */\n");
    let mut seen = BTreeSet::new();
    for p in system.devices.iter().filter(|p| !image.contains_key(&p.name)) {
        let part = parts.get(&p.name).ok_or(format!("no SystemVerilog for {}", p.name))?;
        for (path, text) in &part.rtl {
            if seen.insert(path) {
                o += text;
            }
        }
    }
    o += core;
    for (n, arrays) in &image {
        let d = parts[n].spec.as_ref().expect("only devices with specs are flashed");
        o += &super::sv_device::flashed(d, &flashed_module(n), arrays)?;
    }
    o += &flashed(system, &image.keys().cloned().collect())?;
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{pins, wide_system};

    #[test]
    fn interrupt_lines_are_ored_into_the_core() {
        let none = emit(&wide_system()).unwrap();
        assert!(none.contains("    assign core_irq = 1'b0;\n"), "{none}");
        let mut s = wide_system();
        for i in [2, 5] {
            s.devices[i].contract.as_mut().unwrap().irq = true;
        }
        let two = emit(&s).unwrap();
        assert!(two.contains("    logic [7:0] rdata_pins;\n    logic irq_pins;\n    pins_device dev_pins ("), "{two}");
        assert!(two.contains(".tick(retire),\n        .p_leds(io_pins_leds),\n        .p_buttons(io_pins_buttons),\n        .irq(irq_pins)\n"));
        assert!(two.contains("    assign core_irq = irq_pins | irq_timer;\n"), "{two}");
    }

    /// Instance `device` of contract `small` once made module
    /// `small_device_device`, which is contract `small_device`'s module.
    #[test]
    fn each_module_is_declared_once() {
        let mut system = wide_system();
        system.devices.retain(|p| p.name == "mem" || p.name == "bank");
        system.devices[0].name = "device".into();
        system.devices[1].contract.as_mut().unwrap().name = "small_device".into();
        let mut small = pins();
        small.name = "small".into();
        small.write = "".into();
        let bank = vec![("bank.sv".into(), "module small_device_device;\nendmodule\n".into())];
        let parts = BTreeMap::from([
            ("device".into(), Part { spec: Some(small), rtl: vec![] }),
            ("bank".into(), Part { spec: None, rtl: bank }),
        ]);
        let sv = flashed_file(&system, &parts, "module wide_core;\nendmodule\n", &[1]).unwrap();
        let names = sv.lines().filter_map(|l| l.strip_prefix("module "));
        let mut modules: Vec<&str> = names.map(|l| l.split([' ', ';', '(']).next().unwrap()).collect();
        let count = modules.len();
        modules.sort();
        modules.dedup();
        assert_eq!(modules.len(), count, "{modules:?}");
    }
}
