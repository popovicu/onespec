//! The core in SystemVerilog: the machine's registers (`rf_<file>`, and
//! `sr_<name>` for state registers), a
//! decoder over the instruction's fields (`fd_<format>_<field>`), each
//! instruction's semantics as combinational logic, and a state machine on
//! a bus that moves one byte per cycle.
//!
//! An instruction is fetched a byte at a time, in the ISA's byte order;
//! then, if its semantics read memory, the value is loaded the same way;
//! then, if they write memory, it is stored; then the instruction commits:
//! `pc` and the registers change, and `retire` is high for that cycle.
//! What an instruction does is computed from the state before it, the
//! instruction, and the loaded value, as in the semantics language.
//!
//! Where an instruction's fetch would start, a high `irq` and the ISA's
//! interrupt `when` send the core to ENTER instead, which commits the
//! interrupt's `then` (computed as an instruction's semantics are) and
//! raises `entered` for that cycle; then fetching starts at the new `pc`.

use super::rust::{exact_uint, header};
use super::sv_expr::{Sv, lets};
use crate::sem::ast::Place;
use crate::sem::parse::parse;
use crate::spec::{Endian, Isa, mask};
use std::fmt::Write;

pub fn emit(isa: &Isa) -> Result<String, String> {
    exact_uint(isa.word_bits, "words")?;
    let (w, a, i) = (isa.word_bits, isa.address_bits, isa.insn_bits);
    let regs: u32 = isa.regfiles.iter().map(|r| r.count).sum::<u32>() + isa.state.len() as u32;
    if regs > 255 {
        return Err("RTL: more than 255 registers".into());
    }
    let mut o = header(&isa.name, "core, in SystemVerilog.").replace("//!", "//");
    writeln!(
        o,
        "module {name}_core (
    input  logic         clk,
    input  logic         reset,
    // The bus: one byte read or written per cycle.
    output logic [{am}:0] bus_addr,
    output logic         bus_read,
    output logic         bus_write,
    output logic [7:0]   bus_wdata,
    input  logic [7:0]   bus_rdata,
    // High for the cycle an instruction commits; retired_pc is its address.
    output logic         retire,
    output logic [{am}:0] retired_pc,
    output logic [{am}:0] pc_now,
    output logic         fault,
    // A device asks for an interrupt; entered is high for the cycle the
    // core takes one.
    input  logic         irq,
    output logic         entered,
    // Any register, for testbenches: each file's registers in turn, the
    // state registers, then pc. debug_we writes debug_wdata to it, while the core waits to fetch.
    input  logic [7:0]   debug_sel,
    output logic [{wm}:0] debug_value,
    input  logic         debug_we,
    input  logic [{wm}:0] debug_wdata
);",
        name = isa.name,
        am = a - 1,
        wm = w - 1,
    )
    .unwrap();
    o += "    typedef enum logic [2:0] {FETCH, EXEC, LOAD, LOADED, STORE, COMMIT, FAULT, ENTER} state_t;\n";
    o += "    state_t state;\n";
    writeln!(o, "    logic [{}:0] pc, next_pc, int_pc;\n    logic [{}:0] insn;", a - 1, i - 1).unwrap();
    o += "    // Whether the core takes an interrupt now, rather than fetch.\n    logic take, enter;\n";
    for r in &isa.regfiles {
        writeln!(o, "    logic [{}:0] rf_{n} [{c}], next_rf_{n} [{c}];", w - 1, n = r.name, c = r.count).unwrap();
    }
    for r in &isa.state {
        writeln!(o, "    logic [{}:0] sr_{n}, next_sr_{n}, int_sr_{n};", w - 1, n = r.name).unwrap();
    }
    let mut temporaries = Vec::new();
    for insn in &isa.insns {
        lets(&parse(&insn.semantics).map_err(|e| e.msg)?, &mut temporaries);
    }
    if let Some(i) = &isa.interrupt {
        lets(&parse(&i.then).map_err(|e| e.msg)?, &mut temporaries);
    }
    let (execute, loads) = execute(isa, &temporaries)?;
    o += "    // The byte within the current access, and what LOAD read.\n    logic [3:0] count;\n";
    if loads {
        writeln!(o, "    logic [{}:0] loaded;", w - 1).unwrap();
    } else {
        o += "    // No instruction reads memory, so nothing reads this.\n";
        writeln!(o, "    /* verilator lint_off UNUSEDSIGNAL */\n    logic [{}:0] loaded;\n    /* verilator lint_on UNUSEDSIGNAL */", w - 1).unwrap();
    }
    writeln!(
        o,
        "    // What the instruction asks of memory.
    logic do_load, do_store, illegal;
    logic [{am}:0] load_addr, store_addr;
    logic [3:0] load_bytes, store_bytes;
    logic [{wm}:0] store_value;",
        am = a - 1,
        wm = w - 1
    )
    .unwrap();
    // The operand fields of every format, by format.
    o += "    /* verilator lint_off UNUSEDSIGNAL */\n";
    for f in &isa.formats {
        for (x, lsb) in f.layout().into_iter().filter(|(x, _)| !x.fixed) {
            writeln!(o, "    wire [{}:0] fd_{}_{} = insn[{}:{lsb}];", x.width - 1, f.name, x.name, lsb + x.width - 1)
                .unwrap();
        }
    }
    o += "    /* verilator lint_on UNUSEDSIGNAL */\n";
    for t in &temporaries {
        writeln!(o, "    logic [{}:0] l_{t};", w - 1).unwrap();
    }
    o += &execute;
    o += &machine(isa);
    o += "endmodule\n";
    Ok(o)
}

/// The combinational block: what the instruction in `insn` does, and
/// whether any instruction reads memory.
fn execute(isa: &Isa, temporaries: &[String]) -> Result<(String, bool), String> {
    let (w, a) = (isa.word_bits, isa.address_bits);
    let mut o = String::from("\n    always_comb begin\n        next_pc = pc;\n");
    for r in &isa.regfiles {
        writeln!(o, "        next_rf_{n} = rf_{n};", n = r.name).unwrap();
    }
    for r in &isa.state {
        writeln!(o, "        next_sr_{n} = sr_{n};", n = r.name).unwrap();
    }
    o += "        {do_load, do_store, illegal} = 3'b000;\n";
    o += "        {load_addr, store_addr, load_bytes, store_bytes, store_value} = '0;\n";
    for t in temporaries {
        writeln!(o, "        l_{t} = '0;").unwrap();
    }
    let mut lead = "if";
    let loads = std::cell::Cell::new(false);
    for insn in &isa.insns {
        let f = isa.format(&insn.format).unwrap();
        let (m, v) = insn.match_bits(f);
        let mut test = format!("(insn & {i}'h{m:x}) == {i}'h{v:x}", i = isa.insn_bits);
        // A register field that can name more registers than its file has.
        for (x, _) in f.layout() {
            let Some(file) = &x.regfile else { continue };
            let count = isa.regfiles.iter().find(|r| &r.name == file).unwrap().count as u64;
            if count < 1 << x.width {
                write!(test, " && fd_{}_{} < {}'d{count}", f.name, x.name, x.width).unwrap();
            }
        }
        writeln!(o, "        {lead} ({test}) begin  // {}", insn.name).unwrap();
        lead = "end else if";
        let name = |n: &str| {
            if n == "pc" {
                return Some(format!("{w}'(pc)"));
            }
            if isa.state.iter().any(|r| r.name == n) {
                return Some(format!("sr_{n}"));
            }
            let x = f.fields.iter().find(|x| x.name == n)?;
            let field = format!("fd_{}_{n}", f.name);
            Some(match &x.regfile {
                Some(file) => format!("rf_{file}[{field}]"),
                None if x.width == w => field,
                None if x.signed => format!("{{{{{}{{{field}[{}]}}}}, {field}}}", w - x.width, x.width - 1),
                None => format!("{w}'({field})"),
            })
        };
        let load = |_: u32, _: &str| {
            loads.set(true);
            "loaded".to_string()
        };
        let element = |_: &str, _: &str| unreachable!("instructions have no arrays");
        let request = |bits: u32, addr: &str| {
            format!("do_load = 1'b1;\nload_addr = {a}'({addr});\nload_bytes = 4'd{};", bits / 8)
        };
        let sv = Sv { w, name: &name, load: &load, element: &element, request: &request };
        let assign = |sv: &Sv, place: &Place, value: String| match place {
            Place::Name(n, _) if n == "pc" => format!("next_pc = {a}'({value});"),
            Place::Name(n, _) if isa.state.iter().any(|r| &r.name == n) => format!("next_sr_{n} = {value};"),
            Place::Name(n, _) => {
                let file = f.fields.iter().find(|x| &x.name == n).and_then(|x| x.regfile.clone()).unwrap();
                format!("next_rf_{file}[fd_{}_{n}] = {value};", f.name)
            }
            Place::Mem { bits, addr, .. } => format!(
                "do_store = 1'b1;\nstore_addr = {a}'({});\nstore_bytes = 4'd{};\nstore_value = {value};",
                sv.expr(addr),
                bits / 8
            ),
            Place::Index { .. } => unreachable!("instructions have no arrays"),
        };
        sv.block(&mut o, &parse(&insn.semantics).map_err(|e| e.msg)?, 3, &assign);
    }
    o += "        end else begin\n            illegal = 1'b1;\n        end\n";
    // Constant registers keep their value whatever the semantics did.
    for r in &isa.regfiles {
        for c in &r.constants {
            writeln!(o, "        next_rf_{}[{}] = {w}'h{:x};", r.name, c.index, c.value & mask(w)).unwrap();
        }
    }
    o += &interrupt(isa)?;
    o += "    end\n    assign enter = state == FETCH && count == 0 && irq && take;\n";
    Ok((o, loads.get()))
}

/// The end of the combinational block, for interrupts: whether `when`
/// holds (`take`), and the `pc` and state registers `then` leaves
/// (`int_*`). It shares the block, and so its temporaries, with the
/// instructions.
fn interrupt(isa: &Isa) -> Result<String, String> {
    let (w, a) = (isa.word_bits, isa.address_bits);
    let mut o = String::from("        // Taking an interrupt.\n        int_pc = pc;\n");
    for r in &isa.state {
        writeln!(o, "        int_sr_{n} = sr_{n};", n = r.name).unwrap();
    }
    let Some(i) = &isa.interrupt else {
        return Ok(o + "        take = 1'b0;\n");
    };
    let name = |n: &str| match n {
        "pc" => Some(format!("{w}'(pc)")),
        _ => Some(format!("sr_{n}")).filter(|_| isa.state.iter().any(|r| r.name == n)),
    };
    let load = |_: u32, _: &str| unreachable!("an interrupt has no memory");
    let element = |_: &str, _: &str| unreachable!("an interrupt has no arrays");
    let request = |_: u32, _: &str| unreachable!("an interrupt has no memory");
    let sv = Sv { w, name: &name, load: &load, element: &element, request: &request };
    let when = crate::sem::parse::parse_expr(&i.when).map_err(|e| e.msg)?;
    writeln!(o, "        take = {} != {w}'h0;", sv.expr(&when)).unwrap();
    let assign = |_: &Sv, place: &Place, value: String| match place {
        Place::Name(n, _) if n == "pc" => format!("int_pc = {a}'({value});"),
        Place::Name(n, _) => format!("int_sr_{n} = {value};"),
        _ => unreachable!("an interrupt assigns only pc and state registers"),
    };
    sv.block(&mut o, &parse(&i.then).map_err(|e| e.msg)?, 2, &assign);
    Ok(o)
}

/// The debug port's writes: each register that is not a constant.
fn debug_writes(isa: &Isa) -> String {
    let mut o = String::new();
    let mut k = 0;
    for r in &isa.regfiles {
        for j in 0..r.count {
            if !r.constants.iter().any(|c| c.index == j) {
                writeln!(o, "                8'd{k}: rf_{}[{j}] <= debug_wdata;", r.name).unwrap();
            } else {
                writeln!(o, "                8'd{k}: ;  // a constant").unwrap();
            }
            k += 1;
        }
    }
    for r in &isa.state {
        writeln!(o, "                8'd{k}: sr_{} <= debug_wdata;", r.name).unwrap();
        k += 1;
    }
    o
}

/// The state machine, the bus, and the debug port.
fn machine(isa: &Isa) -> String {
    let (w, i) = (isa.word_bits, isa.insn_bits);
    let big = isa.endian == Endian::Big;
    // A byte of an access, in the ISA's order: the next one is shifted in
    // at the bottom (big-endian) or placed above those before (little).
    let take = |into: &str, bits: u32| {
        if bits == 8 {
            format!("{into} <= bus_rdata;")
        } else if big {
            format!("{into} <= {{{into}[{}:0], bus_rdata}};", bits - 9)
        } else {
            format!("{into} <= {into} | ({bits}'(bus_rdata) << (count * 8));")
        }
    };
    let store_byte = if big {
        "8'(store_value >> ((store_bytes - 4'd1 - count) * 8))".to_string()
    } else {
        "8'(store_value >> (count * 8))".to_string()
    };
    let mut enter = String::new();
    for r in &isa.state {
        writeln!(enter, "                    sr_{n} <= int_sr_{n};", n = r.name).unwrap();
    }
    let mut o = String::new();
    writeln!(
        o,
        "
    always_comb begin
        bus_read = (state == FETCH && !enter) || state == LOAD;
        bus_write = state == STORE;
        bus_wdata = state == STORE ? {store_byte} : 8'h0;
        case (state)
            LOAD: bus_addr = load_addr + {a}'(count);
            STORE: bus_addr = store_addr + {a}'(count);
            default: bus_addr = pc + {a}'(count);
        endcase
        retire = state == COMMIT;
        retired_pc = pc;
        pc_now = pc;
        fault = state == FAULT;
        entered = state == ENTER;
    end

    always_ff @(posedge clk) begin
        if (reset) begin
            state <= FETCH;
            pc <= '0;
            count <= '0;
            insn <= '0;
            loaded <= '0;",
        a = isa.address_bits
    )
    .unwrap();
    for r in &isa.regfiles {
        writeln!(o, "            for (int k = 0; k < {}; k++) rf_{}[k] <= '0;", r.count, r.name).unwrap();
        for c in &r.constants {
            writeln!(o, "            rf_{}[{}] <= {w}'h{:x};", r.name, c.index, c.value & mask(w)).unwrap();
        }
    }
    for r in &isa.state {
        writeln!(o, "            sr_{} <= {w}'h{:x};", r.name, r.reset).unwrap();
    }
    writeln!(
        o,
        "        end else if (debug_we) begin
            case (debug_sel)
{debug_writes}                default: pc <= {a}'(debug_wdata);
            endcase
        end else begin
            case (state)
                FETCH: begin
                    if (enter) begin
                        state <= ENTER;
                    end else begin
                        {fetch}
                        count <= count + 4'd1;
                        if (count == 4'd{last}) begin
                            count <= '0;
                            state <= EXEC;
                        end
                    end
                end
                ENTER: begin
                    pc <= int_pc;
{enter}                    state <= FETCH;
                end
                EXEC: begin
                    loaded <= '0;
                    if (illegal) state <= FAULT;
                    else if (do_load) state <= LOAD;
                    else if (do_store) state <= STORE;
                    else state <= COMMIT;
                end
                LOAD: begin
                    {load}
                    count <= count + 4'd1;
                    if (count == load_bytes - 4'd1) begin
                        count <= '0;
                        state <= LOADED;
                    end
                end
                LOADED: state <= do_store ? STORE : COMMIT;
                STORE: begin
                    count <= count + 4'd1;
                    if (count == store_bytes - 4'd1) begin
                        count <= '0;
                        state <= COMMIT;
                    end
                end
                COMMIT: begin
                    pc <= next_pc;",
        fetch = take("insn", i).replace("<= insn |", "<= (count == 0 ? '0 : insn) |"),
        last = i / 8 - 1,
        load = take("loaded", w),
        debug_writes = debug_writes(isa),
        enter = enter,
        a = isa.address_bits,
    )
    .unwrap();
    for r in &isa.regfiles {
        writeln!(o, "                    rf_{n} <= next_rf_{n};", n = r.name).unwrap();
    }
    for r in &isa.state {
        writeln!(o, "                    sr_{n} <= next_sr_{n};", n = r.name).unwrap();
    }
    o += "                    state <= FETCH;\n                end\n                default: ;\n            endcase\n        end\n    end\n";
    // The debug port.
    o += "\n    always_comb begin\n        case (debug_sel)\n";
    let mut k = 0;
    for r in &isa.regfiles {
        for j in 0..r.count {
            writeln!(o, "            8'd{k}: debug_value = rf_{}[{j}];", r.name).unwrap();
            k += 1;
        }
    }
    for r in &isa.state {
        writeln!(o, "            8'd{k}: debug_value = sr_{};", r.name).unwrap();
        k += 1;
    }
    o += "            default: debug_value = '0;\n        endcase\n    end\n";
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{reg, tiny};

    #[test]
    fn spec_names_cannot_clash_with_the_cores_own() {
        // A register file named like the core's byte counter.
        let mut isa = tiny();
        isa.regfiles[0].name = "count".into();
        for f in &mut isa.formats {
            for x in &mut f.fields {
                if x.regfile.is_some() {
                    x.regfile = Some("count".into());
                }
            }
        }
        let sv = emit(&isa).unwrap();
        assert!(sv.contains("logic [15:0] rf_count [4], next_rf_count [4];"), "{sv}");
        assert!(sv.contains("    logic [3:0] count;\n"), "{sv}");
        assert!(sv.contains("next_rf_count[fd_A_rd] = rf_count[fd_A_rs];"), "{sv}");
    }

    #[test]
    fn loaded_is_waived_only_when_nothing_loads() {
        let plain = "    logic [3:0] count;\n    logic [15:0] loaded;\n";
        assert!(emit(&tiny()).unwrap().contains(plain));
        let mut isa = tiny();
        isa.insns.retain(|i| i.name != "ld");
        let waived = "    /* verilator lint_off UNUSEDSIGNAL */\n    logic [15:0] loaded;\n";
        assert!(emit(&isa).unwrap().contains(waived));
    }

    #[test]
    fn interrupts_enter_instead_of_fetching() {
        let mut isa = tiny();
        isa.state = vec![reg("ie", 0), reg("epc", 0)];
        let (when, then) = ("ie & 1".to_string(), "let t = pc; epc <- t; ie <- 0; pc <- 0x10".to_string());
        isa.interrupt = Some(crate::spec::Interrupt { when, then, when_tree: None, then_tree: None });
        let sv = emit(&isa).unwrap();
        for line in [
            "        take = (sr_ie & 16'h1) != 16'h0;\n        l_t = 16'(pc);\n        int_sr_epc = l_t;\n",
            "        int_sr_ie = 16'h0;\n        int_pc = 8'(16'h10);\n    end\n",
            "    assign enter = state == FETCH && count == 0 && irq && take;\n",
            "        bus_read = (state == FETCH && !enter) || state == LOAD;\n",
            "                    if (enter) begin\n                        state <= ENTER;\n",
            "                ENTER: begin\n                    pc <= int_pc;\n                    sr_ie <= int_sr_ie;\n",
        ] {
            assert!(sv.contains(line), "{line}");
        }
        // Without an interrupt, the core never enters.
        assert!(emit(&tiny()).unwrap().contains("        int_pc = pc;\n        take = 1'b0;\n    end\n"));
    }

    #[test]
    fn state_registers_commit_reset_and_debug() {
        let mut isa = tiny();
        isa.state = vec![reg("flag", 1)];
        isa.insns[0].semantics = "rd <- flag; flag <- rs; pc <- pc + 1".into();
        let sv = emit(&isa).unwrap();
        for line in [
            "    logic [15:0] sr_flag, next_sr_flag, int_sr_flag;\n",
            "next_rf_r[fd_A_rd] = sr_flag;\n",
            "next_sr_flag = rf_r[fd_A_rs];\n",
            "            sr_flag <= 16'h1;\n",
            "                    sr_flag <= next_sr_flag;\n",
            "                8'd4: sr_flag <= debug_wdata;\n",
            "            8'd4: debug_value = sr_flag;\n",
        ] {
            assert!(sv.contains(line), "{line}");
        }
    }
}
