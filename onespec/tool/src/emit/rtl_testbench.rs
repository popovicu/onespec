//! A C++ testbench for the generated core, for Verilator: it runs a program
//! from plain memory and prints a trace in the simulator's `--trace` form,
//! one line per instruction retired, so the two can be compared. With
//! `--corpus`, it runs the conformance corpus that `<isa>_corpus` wrote,
//! one instruction per case, and prints what each ends with as that does.

use super::rust::header;
use crate::spec::Isa;
use std::fmt::Write;

pub fn emit(isa: &Isa) -> Result<String, String> {
    let names = debug_names(isa);
    let mut o = header(&isa.name, "RTL testbench: runs a program on the core and prints a trace.").replace("//!", "//");
    writeln!(o, "// Usage: <program.bin> [max steps], or --corpus <cases>\n").unwrap();
    o += "#include <cstdint>\n#include <cstdio>\n#include <cstdlib>\n#include <fstream>\n#include <iterator>\n";
    o += "#include <map>\n#include <string>\n#include <vector>\n";
    writeln!(o, "#include \"V{}_core.h\"\n", isa.name).unwrap();
    writeln!(
        o,
        "// Every register, in the core's debug order.\nstatic const char* const NAMES[] = {{{}}};",
        names.join(", ")
    )
    .unwrap();
    writeln!(o, "static const int REGISTERS = {};\n", names.len()).unwrap();
    o += &TESTBENCH.replace("CORE", &format!("V{}_core", isa.name));
    Ok(o)
}

/// Every register the core's debug port reaches, but `pc`, as C strings,
/// in its order: each file's registers, then the state registers.
fn debug_names(isa: &Isa) -> Vec<String> {
    let files = isa.regfiles.iter().flat_map(|r| (0..r.count).map(move |i| format!("\"{}{i}\"", r.name)));
    files.chain(isa.state.iter().map(|r| format!("{:?}", r.name))).collect()
}

/// CORE is filled in.
const TESTBENCH: &str = r#"// One clock cycle with nothing on the bus.
static void tick(CORE& core) {
    core.clk = 0;
    core.eval();
    core.clk = 1;
    core.eval();
}

// Runs each case of a corpus file for one instruction: memory, every
// register and pc set through the debug port, then the core runs until
// the instruction retires.
static int corpus(const char* path) {
    std::ifstream in(path);
    if (!in) {
        std::fprintf(stderr, "cannot read %s\n", path);
        return 2;
    }
    CORE core;
    std::string line, label;
    std::vector<unsigned char> before;
    std::vector<unsigned long long> regs;
    unsigned long long pc = 0;
    while (std::getline(in, line)) {
        if (line.rfind("case ", 0) == 0) {
            label = line.substr(5);
            regs.clear();
        } else if (line.rfind("mem ", 0) == 0) {
            before.clear();
            for (size_t i = 4; i + 1 < line.size(); i += 2) before.push_back(std::stoul(line.substr(i, 2), nullptr, 16));
        } else if (line.rfind("reg ", 0) == 0) {
            regs.push_back(std::stoull(line.substr(4), nullptr, 0));
        } else if (line.rfind("pc ", 0) == 0) {
            pc = std::stoull(line.substr(3), nullptr, 0);
        } else if (line == "run") {
            std::map<unsigned long long, unsigned char> memory;
            for (size_t i = 0; i < before.size(); i++) memory[i] = before[i];
            core.debug_we = 0;
            core.reset = 1;
            tick(core);
            core.reset = 0;
            core.debug_we = 1;
            for (int k = 0; k <= REGISTERS; k++) {
                core.debug_sel = k;
                core.debug_wdata = k < REGISTERS ? regs[k] : pc;
                tick(core);
            }
            core.debug_we = 0;
            const char* ended = "stuck";
            for (int cycle = 0; cycle < 1000; cycle++) {
                core.clk = 0;
                core.eval();
                auto at = memory.find(core.bus_addr);
                core.bus_rdata = at == memory.end() ? 0 : at->second;
                core.eval();
                if (core.fault) {
                    ended = "fault";
                    break;
                }
                bool retiring = core.retire;
                if (core.bus_write) memory[core.bus_addr] = core.bus_wdata;
                core.clk = 1;
                core.eval();
                if (retiring) {
                    ended = nullptr;
                    break;
                }
            }
            if (ended) {
                std::printf("%s: %s\n", label.c_str(), ended);
                continue;
            }
            std::printf("%s: pc=0x%llx", label.c_str(), (unsigned long long)core.pc_now);
            for (int k = 0; k < REGISTERS; k++) {
                core.debug_sel = k;
                core.eval();
                std::printf(" %s=0x%llx", NAMES[k], (unsigned long long)core.debug_value);
            }
            for (auto& [addr, byte] : memory) {
                if ((addr < before.size() ? before[addr] : 0) != byte) std::printf(" mem[0x%llx]=0x%x", addr, byte);
            }
            std::printf("\n");
        }
    }
    return 0;
}

int main(int argc, char** argv) {
    if (argc == 3 && std::string(argv[1]) == "--corpus") return corpus(argv[2]);
    if (argc < 2) {
        std::fprintf(stderr, "usage: %s <program.bin> [max steps]\n", argv[0]);
        return 2;
    }
    std::ifstream in(argv[1], std::ios::binary);
    if (!in) {
        std::fprintf(stderr, "cannot read %s\n", argv[1]);
        return 2;
    }
    std::vector<unsigned char> program((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
    unsigned long long max_steps = argc > 2 ? std::strtoull(argv[2], nullptr, 0) : 10000000;
    std::map<unsigned long long, unsigned char> memory;
    for (size_t i = 0; i < program.size(); i++) memory[i] = program[i];

    CORE core;
    auto registers = [&](unsigned long long* out) {
        for (int k = 0; k < REGISTERS; k++) {
            core.debug_sel = k;
            core.eval();
            out[k] = core.debug_value;
        }
    };
    core.reset = 1;
    core.clk = 0;
    core.eval();
    core.clk = 1;
    core.eval();
    core.reset = 0;
    unsigned long long before[REGISTERS], after[REGISTERS];
    registers(before);

    unsigned long long steps = 0;
    std::vector<std::pair<unsigned long long, unsigned>> writes;
    while (steps < max_steps) {
        // The bus answers within the cycle; writes land on the clock edge.
        core.clk = 0;
        core.eval();
        auto at = memory.find(core.bus_addr);
        core.bus_rdata = at == memory.end() ? 0 : at->second;
        core.eval();
        if (core.fault) {
            std::printf("fault after %llu steps\n", steps);
            return 1;
        }
        bool retiring = core.retire;
        unsigned long long pc = core.retired_pc;
        if (core.bus_write) {
            memory[core.bus_addr] = core.bus_wdata;
            writes.push_back({core.bus_addr, core.bus_wdata});
        }
        core.clk = 1;
        core.eval();
        if (!retiring) continue;
        steps++;
        registers(after);
        std::printf("0x%llx", pc);
        for (int k = 0; k < REGISTERS; k++) {
            if (after[k] != before[k]) std::printf(" %s=0x%llx", NAMES[k], after[k]);
            before[k] = after[k];
        }
        for (auto& [addr, value] : writes) std::printf(" mem[0x%llx]=0x%x", addr, value);
        writes.clear();
        std::printf("\n");
        if (core.pc_now == pc) {
            std::printf("halted after %llu steps\n", steps);
            return 0;
        }
    }
    std::printf("gave up after %llu steps\n", steps);
    return 1;
}
"#;

/// The testbench for a system's top module: it loads a program over the
/// bus, runs it, prints the trace with each instruction's writes and the
/// level outputs it changed, and then what each level output holds, as the
/// system simulator does with `--trace`.
pub fn emit_system(system: &crate::system::System) -> Result<String, String> {
    system_testbench(system, false)
}

/// The testbench for a flashed system's top: it runs the program the
/// system holds.
pub fn emit_flashed(system: &crate::system::System) -> Result<String, String> {
    system_testbench(system, true)
}

fn system_testbench(system: &crate::system::System, flashed: bool) -> Result<String, String> {
    let isa = system.isa.as_ref().expect("checked systems carry their ISA");
    let names = debug_names(isa);
    let (mut level_names, mut level_values) = (Vec::new(), Vec::new());
    for p in &system.devices {
        for port in p.contract().ports.iter().filter(|port| !port.input) {
            level_names.push(format!("\"{}.{}\"", p.name, port.name));
            level_values.push(format!("(unsigned long long)top.io_{}_{}", p.name, port.name));
        }
    }
    let mut o =
        header(&system.name, "RTL testbench: runs a program on the system and prints a trace.").replace("//!", "//");
    writeln!(o, "// Usage: {}[max steps]\n", if flashed { "" } else { "<program.bin> " }).unwrap();
    o += "#include <cstdio>\n#include <cstdlib>\n#include <fstream>\n#include <iterator>\n#include <vector>\n";
    writeln!(o, "#include \"V{}_top.h\"\n", system.name).unwrap();
    writeln!(o, "static const char* const NAMES[] = {{{}}};", names.join(", ")).unwrap();
    writeln!(o, "static const int REGISTERS = {};", names.len()).unwrap();
    writeln!(o, "static const std::vector<const char*> LEVELS = {{{}}};\n", level_names.join(", ")).unwrap();
    let (args, load) = if flashed { (FLASHED_ARGS, "") } else { (LOADED_ARGS, LOAD) };
    o += &SYSTEM
        .replace("TOP", &format!("V{}_top", system.name))
        .replace("ARGS", args)
        .replace("LOAD", load)
        .replace("LEVEL_VALUES", &level_values.join(", "));
    Ok(o)
}

/// A loaded system's arguments.
const LOADED_ARGS: &str = r#"    if (argc < 2) {
        std::fprintf(stderr, "usage: %s <program.bin> [max steps]\n", argv[0]);
        return 2;
    }
    std::ifstream in(argv[1], std::ios::binary);
    if (!in) {
        std::fprintf(stderr, "cannot read %s\n", argv[1]);
        return 2;
    }
    std::vector<unsigned char> program((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
    unsigned long long max_steps = argc > 2 ? std::strtoull(argv[2], nullptr, 0) : 10000000;
"#;

const LOAD: &str = r#"    // The program goes over the bus from address 0, the core held in reset.
    top.load = 1;
    for (size_t i = 0; i < program.size(); i++) {
        top.load_addr = i;
        top.load_data = program[i];
        tick();
    }
    top.load = 0;
"#;

/// A flashed system's: it already holds its program.
const FLASHED_ARGS: &str = r#"    unsigned long long max_steps = argc > 1 ? std::strtoull(argv[1], nullptr, 0) : 10000000;
"#;

/// TOP, ARGS, LOAD, and LEVEL_VALUES are filled in.
const SYSTEM: &str = r#"int main(int argc, char** argv) {
ARGS    TOP top;
    auto tick = [&]() {
        top.clk = 0;
        top.eval();
        top.clk = 1;
        top.eval();
    };
    auto registers = [&](unsigned long long* out) {
        for (int k = 0; k < REGISTERS; k++) {
            top.debug_sel = k;
            top.eval();
            out[k] = top.debug_value;
        }
    };
    top.reset = 1;
    tick();
    top.reset = 0;
LOAD    // Each level output, in the order of LEVELS.
    auto levels = [&]() { return std::vector<unsigned long long>{LEVEL_VALUES}; };
    unsigned long long before[REGISTERS], after[REGISTERS];
    registers(before);
    auto shown = levels();
    const char* ended = nullptr;
    unsigned long long steps = 0;
    std::vector<std::pair<unsigned long long, unsigned>> writes;
    while (!ended) {
        if (steps == max_steps) {
            ended = "gave up";
            break;
        }
        top.clk = 0;
        top.eval();
        if (top.fault) {
            ended = "fault";
            break;
        }
        if (top.core_write) writes.push_back({top.core_addr, top.core_wdata});
        // An instruction retires, or the core takes an interrupt.
        bool retiring = top.retire || top.entered;
        unsigned long long pc = top.retired_pc;
        top.clk = 1;
        top.eval();
        if (!retiring) continue;
        steps++;
        registers(after);
        std::printf("0x%llx", pc);
        for (int k = 0; k < REGISTERS; k++) {
            if (after[k] != before[k]) std::printf(" %s=0x%llx", NAMES[k], after[k]);
            before[k] = after[k];
        }
        for (auto& [addr, value] : writes) std::printf(" mem[0x%llx]=0x%x", addr, value);
        writes.clear();
        auto now = levels();
        for (size_t k = 0; k < now.size(); k++) {
            if (now[k] != shown[k]) std::printf(" %s=0x%llx", LEVELS[k], now[k]);
        }
        shown = now;
        std::printf("\n");
        if (top.pc_now == pc) ended = "halted";
    }
    std::printf("%s after %llu steps\n", ended, steps);
    for (size_t k = 0; k < shown.size(); k++) std::printf("level %s: 0x%llx\n", LEVELS[k], shown[k]);
    return 0;
}
"#;
