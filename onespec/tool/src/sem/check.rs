//! Checks a parsed semantics body against a `Context`: the names it may
//! use and what it may do with them.
//!
//! Rules:
//! - A name is one the context defines, or an earlier `let` in scope.
//! - A name is read and assigned only as its context allows; arrays only
//!   through an index.
//! - On every path, each required name (an instruction's `pc`) is assigned
//!   exactly once, and no other name is assigned twice.
//! - `memN` accesses, where the context allows memory, are whole bytes and
//!   at most one word wide.
//! - Memory is read at most once on every path, so a core reads it in one
//!   load (a conditional's two values count as two reads), and never in a
//!   branch of `?:`, so a core can ask for the load before the statement.
//! - An array is assigned at most once on every path, so a device in
//!   hardware writes it through one port.
//! - Nothing touches memory after a memory write on the same path, so
//!   writing memory immediately is the same as writing it at the end. Where
//!   the context asks for it, the same holds for every name.
//! - Integer literals fit in a word.

use super::Error;
use super::ast::{Expr, Place, Stmt};
use crate::spec::{Format, Isa, mask};
use std::collections::BTreeSet;

/// What a body of semantics may refer to.
pub struct Context {
    pub word_bits: u32,
    pub names: Vec<Name>,
    /// Names assigned exactly once on every path.
    pub required: Vec<String>,
    /// Whether `memN[...]` may be used.
    pub memory: bool,
    /// Whether every name, not only memory, must not be read after it is
    /// assigned on the same path.
    pub no_read_after_write: bool,
}

/// One name a context defines.
pub struct Name {
    pub name: String,
    /// Whether it is an array, used as `name[index]`.
    pub array: bool,
    /// Whether it may be read, or why not.
    pub read: Result<(), String>,
    /// Whether it may be assigned, or why not.
    pub write: Result<(), String>,
}

impl Context {
    /// What an instruction of `format` sees: `pc`, which it must assign,
    /// the ISA's state registers, its operands, and memory.
    pub fn instruction(isa: &Isa, format: &Format) -> Context {
        let mut names = vec![Name { name: "pc".into(), array: false, read: Ok(()), write: Ok(()) }];
        for r in &isa.state {
            names.push(Name { name: r.name.clone(), array: false, read: Ok(()), write: Ok(()) });
        }
        for f in &format.fields {
            let n = &f.name;
            let (read, write) = match (f.fixed, &f.regfile) {
                (true, _) => (
                    Err(format!("{n} is a fixed field; only operands can be read")),
                    Err(format!("{n} is a fixed field and cannot be assigned")),
                ),
                (false, Some(_)) => (Ok(()), Ok(())),
                (false, None) => (Ok(()), Err(format!("{n} is an immediate and cannot be assigned"))),
            };
            names.push(Name { name: n.clone(), array: false, read, write });
        }
        Context {
            word_bits: isa.word_bits,
            names,
            required: vec!["pc".into()],
            memory: true,
            no_read_after_write: false,
        }
    }

    /// What an interrupt's `when` and `then` see: `pc`, which `then` must
    /// assign, and the ISA's state registers.
    pub fn interrupt(isa: &Isa) -> Context {
        let mut names = vec![Name { name: "pc".into(), array: false, read: Ok(()), write: Ok(()) }];
        for r in &isa.state {
            names.push(Name { name: r.name.clone(), array: false, read: Ok(()), write: Ok(()) });
        }
        Context {
            word_bits: isa.word_bits,
            names,
            required: vec!["pc".into()],
            memory: false,
            no_read_after_write: false,
        }
    }

    fn name(&self, name: &str) -> Option<&Name> {
        self.names.iter().find(|n| n.name == name)
    }
}

pub fn check(context: &Context, body: &[Stmt]) -> Vec<Error> {
    let mut c = Checker { context, locals: Vec::new(), errors: Vec::new(), written: Written::new(), branches: 0 };
    let (_, must) = c.block(body, Written::new());
    for name in &context.required {
        if !must.contains(name) {
            c.errors.push(Error::at(0, format!("{name} is not assigned on every path")));
        }
    }
    c.errors
}

/// Checks an expression that stands on its own, such as a condition.
pub fn check_expr(context: &Context, e: &Expr) -> Vec<Error> {
    let mut c = Checker { context, locals: Vec::new(), errors: Vec::new(), written: Written::new(), branches: 0 };
    c.expr(e);
    c.errors
}

struct Checker<'a> {
    context: &'a Context,
    /// `let` names in scope, innermost last.
    locals: Vec<String>,
    errors: Vec<Error>,
    /// What may have been assigned before the current statement.
    written: Written,
    /// How many `?:` branches enclose the expression being checked.
    branches: usize,
}

/// Stands for "memory" among the written names; not a valid identifier.
const MEMORY: &str = "[memory]";
/// Stands for "memory was read" among the written names.
const READ: &str = "[read]";

/// Names assigned so far: on some path (`may`) and on every path (`must`).
/// An assigned array element is recorded as `name[]`.
type Written = BTreeSet<String>;

impl Checker<'_> {
    /// Checks `stmts` given what was already assigned on some path before
    /// them; returns (may, must) after them.
    fn block(&mut self, stmts: &[Stmt], mut may: Written) -> (Written, Written) {
        let scope = self.locals.len();
        let mut must = Written::new();
        for s in stmts {
            self.written = may.clone();
            // A read in this statement counts on every path after it.
            let read = |checker: &Self, may: &mut Written| {
                if checker.written.contains(READ) {
                    may.insert(READ.into());
                }
            };
            match s {
                Stmt::Let { name, pos, value } => {
                    self.expr(value);
                    read(self, &mut may);
                    if self.defined(name) {
                        self.errors.push(Error::at(*pos, format!("{name} is already defined")));
                    }
                    self.locals.push(name.clone());
                }
                Stmt::Assign { place: Place::Mem { bits, pos, addr }, value } => {
                    self.mem(*bits, *pos);
                    self.expr(addr);
                    self.expr(value);
                    read(self, &mut may);
                    may.insert(MEMORY.into());
                }
                Stmt::Assign { place: Place::Name(name, pos), value } => {
                    self.expr(value);
                    read(self, &mut may);
                    self.assignable(name, false, *pos);
                    if !may.insert(name.clone()) {
                        self.errors.push(Error::at(*pos, format!("{name} is assigned more than once")));
                    }
                    must.insert(name.clone());
                }
                Stmt::Assign { place: Place::Index { name, pos, index }, value } => {
                    self.expr(index);
                    self.expr(value);
                    read(self, &mut may);
                    self.assignable(name, true, *pos);
                    if !may.insert(format!("{name}[]")) {
                        self.errors.push(Error::at(*pos, format!("{name} is assigned more than once")));
                    }
                }
                Stmt::If { cond, then, els } => {
                    self.expr(cond);
                    read(self, &mut may);
                    let (may_t, must_t) = self.block(then, may.clone());
                    let (may_e, must_e) = self.block(els, may.clone());
                    may = &may_t | &may_e;
                    must.extend(&must_t & &must_e);
                }
            }
        }
        self.locals.truncate(scope);
        (may, must)
    }

    fn defined(&self, name: &str) -> bool {
        self.locals.iter().any(|l| l == name) || self.context.name(name).is_some()
    }

    fn assignable(&mut self, name: &str, indexed: bool, pos: usize) {
        let msg = match self.context.name(name) {
            Some(n) if n.array != indexed => shape(name, n.array),
            Some(n) => match &n.write {
                Ok(()) => return,
                Err(why) => why.clone(),
            },
            None if self.locals.iter().any(|l| l == name) => format!("{name} is a let binding and cannot be assigned"),
            None => format!("unknown name {name}"),
        };
        self.errors.push(Error::at(pos, msg));
    }

    fn readable(&mut self, name: &str, indexed: bool, pos: usize) {
        let msg = match self.context.name(name) {
            Some(n) if n.array != indexed => shape(name, n.array),
            Some(n) if n.read.is_err() => n.read.clone().unwrap_err(),
            Some(_) if self.context.no_read_after_write && self.written.contains(&key(name, indexed)) => {
                format!("{name} is read after it was assigned")
            }
            Some(_) => return,
            None if !indexed && self.locals.iter().any(|l| l == name) => return,
            None => format!("unknown name {name}"),
        };
        self.errors.push(Error::at(pos, msg));
    }

    fn mem(&mut self, bits: u32, pos: usize) {
        if !self.context.memory {
            self.errors.push(Error::at(pos, "memory cannot be used here"));
            return;
        }
        if self.written.contains(MEMORY) {
            self.errors.push(Error::at(pos, "memory is accessed after it was written"));
        }
        if bits % 8 != 0 || bits == 0 || bits > self.context.word_bits {
            let msg = format!("mem{bits}: accesses must be whole bytes, at most {} bits", self.context.word_bits);
            self.errors.push(Error::at(pos, msg));
        }
    }

    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Int(n, pos) => {
                let bits = self.context.word_bits;
                if *n > mask(bits) {
                    self.errors.push(Error::at(*pos, format!("{n:#x} does not fit in a {bits}-bit word")));
                }
            }
            Expr::Name(name, pos) => self.readable(name, false, *pos),
            Expr::Mem { bits, pos, addr } => {
                self.mem(*bits, *pos);
                if self.branches > 0 {
                    self.errors.push(Error::at(*pos, "memory is read in a branch of ?:; read it in an if instead"));
                }
                if !self.written.insert(READ.into()) {
                    self.errors.push(Error::at(*pos, "memory is read more than once"));
                }
                self.expr(addr);
            }
            Expr::Index { name, pos, index } => {
                self.expr(index);
                self.readable(name, true, *pos);
            }
            Expr::Unary(_, x) => self.expr(x),
            Expr::Binary(_, a, b) => [a, b].into_iter().for_each(|x| self.expr(x)),
            Expr::Cond(c, a, b) => {
                self.expr(c);
                self.branches += 1;
                self.expr(a);
                self.expr(b);
                self.branches -= 1;
            }
        }
    }
}

/// How `name` was misused: indexed though not an array, or the reverse.
fn shape(name: &str, array: bool) -> String {
    if array { format!("{name} is an array; use an element, {name}[...]") } else { format!("{name} is not an array") }
}

/// The written-names key of `name` or of its elements.
fn key(name: &str, indexed: bool) -> String {
    if indexed { format!("{name}[]") } else { name.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sem::parse::parse;
    use crate::testing::{tiny, wide};

    /// Errors for `src` checked against format `fmt` of `wide`, as "pos: msg".
    fn errs(fmt: &str, src: &str) -> Vec<String> {
        let isa = wide();
        let body = parse(src).unwrap();
        check(&Context::instruction(&isa, isa.format(fmt).unwrap()), &body)
            .iter()
            .map(|e| format!("{}: {}", e.pos, e.msg))
            .collect()
    }

    #[test]
    fn shared_test_isas_pass() {
        for isa in [tiny(), wide()] {
            for i in &isa.insns {
                let body = parse(&i.semantics).unwrap();
                assert_eq!(check(&Context::instruction(&isa, isa.format(&i.format).unwrap()), &body), [], "{}", i.name);
            }
        }
    }

    #[test]
    fn names_must_resolve() {
        assert_eq!(errs("R", "rd <- foo; pc <- pc + 4"), ["6: unknown name foo"]);
        assert_eq!(errs("R", "rd <- op; pc <- pc + 4"), ["6: op is a fixed field; only operands can be read"]);
        assert_eq!(errs("R", "foo <- 1; pc <- pc + 4"), ["0: unknown name foo"]);
    }

    #[test]
    fn only_state_can_be_assigned() {
        assert_eq!(errs("M", "off <- 1; pc <- pc + 4"), ["0: off is an immediate and cannot be assigned"]);
        assert_eq!(errs("R", "op <- 1; pc <- pc + 4"), ["0: op is a fixed field and cannot be assigned"]);
        assert_eq!(errs("M", "let t = 1; t <- 2; pc <- t"), ["11: t is a let binding and cannot be assigned"]);
    }

    #[test]
    fn let_bindings_are_fresh_and_scoped() {
        assert_eq!(errs("M", "let rd = 1; pc <- 4"), ["4: rd is already defined"]);
        assert_eq!(errs("M", "let t = 1; let t = 2; pc <- t"), ["15: t is already defined"]);
        assert_eq!(errs("B", "if rs1 == 0 { let t = 1; pc <- t } else { pc <- t }"), ["48: unknown name t"]);
    }

    #[test]
    fn pc_is_assigned_exactly_once_on_every_path() {
        assert_eq!(errs("B", "if rs1 <s rs2 { pc <- pc + off }"), ["0: pc is not assigned on every path"]);
        assert_eq!(errs("N", "pc <- 1; pc <- 2"), ["9: pc is assigned more than once"]);
        assert_eq!(errs("N", "if 1 { pc <- 1 } else { pc <- 2 }"), Vec::<String>::new());
    }

    #[test]
    fn other_state_is_assigned_at_most_once_per_path() {
        let src = "if rs1 == 0 { rd <- 1 } else { rd <- 2 }; rd <- 3; pc <- 4";
        assert_eq!(errs("M", src), ["42: rd is assigned more than once"]);
    }

    #[test]
    fn memory_widths() {
        assert_eq!(errs("M", "rd <- mem12[rs1]; pc <- 4"), ["6: mem12: accesses must be whole bytes, at most 32 bits"]);
        assert_eq!(
            errs("S", "mem64[rs1] <- rs2; pc <- 4"),
            ["0: mem64: accesses must be whole bytes, at most 32 bits"]
        );
    }

    #[test]
    fn no_memory_access_after_a_memory_write() {
        let src = "mem32[rs1] <- rs2; mem32[rs2] <- rs1; pc <- 4";
        assert_eq!(errs("S", src), ["19: memory is accessed after it was written"]);
        let src = "if rs1 == 0 { mem8[rs1] <- k }; rd <- mem8[rs1]; pc <- 4";
        assert_eq!(errs("M", src), ["38: memory is accessed after it was written"]);
    }

    #[test]
    fn memory_is_read_at_most_once_on_every_path() {
        assert_eq!(errs("M", "rd <- mem8[mem8[rs1]]; pc <- 4"), ["11: memory is read more than once"]);
        assert_eq!(errs("M", "rd <- mem8[rs1] + mem8[rd]; pc <- 4"), ["18: memory is read more than once"]);
        // A conditional's two values: each read is in a branch, and the second is a second read.
        let errors = errs("M", "rd <- k ? mem8[rs1] : mem8[rd]; pc <- 4");
        assert!(errors.contains(&"22: memory is read more than once".to_string()), "{errors:?}");
        let src = "let t = mem8[rs1]; if t { rd <- mem8[rd] }; pc <- 4";
        assert_eq!(errs("M", src), ["32: memory is read more than once"]);
        let src = "if k { rd <- mem8[rs1] } else { rd <- mem8[rd] }; pc <- 4";
        assert_eq!(errs("M", src), Vec::<String>::new(), "one read on each path");
        assert_eq!(errs("S", "mem8[rs1] <- mem8[rs2]; pc <- 4"), Vec::<String>::new(), "a read, then a write");
    }

    #[test]
    fn memory_is_not_read_in_a_branch_of_a_conditional() {
        // A core asks for the load before the statement, so a read that
        // only one value of `?:` needs would happen either way.
        let branch = "memory is read in a branch of ?:; read it in an if instead";
        assert_eq!(errs("M", "rd <- k ? mem8[rs1] : 7; pc <- 4"), [format!("10: {branch}")]);
        assert_eq!(errs("M", "rd <- mem8[rs1] == 0 ? 1 : 2; pc <- 4"), Vec::<String>::new(), "in the condition");
        let src = "if k { rd <- mem8[rs1] } else { rd <- 7 }; pc <- 4";
        assert_eq!(errs("M", src), Vec::<String>::new(), "in a branch of if");
    }

    #[test]
    fn an_array_is_assigned_once_on_every_path() {
        // A device in hardware writes each array through one port.
        assert_eq!(device_errs("bytes[0] <- 1; bytes[1] <- 2; value <- 0"), ["15: bytes is assigned more than once"]);
        let src = "if offset { bytes[0] <- 1 } else { bytes[1] <- 2 }; value <- 0";
        assert_eq!(device_errs(src), Vec::<String>::new(), "once on each path");
    }

    #[test]
    fn instructions_have_no_arrays() {
        assert_eq!(errs("M", "rd <- rs1[0]; pc <- 4"), ["6: rs1 is not an array"]);
        assert_eq!(errs("M", "rd[0] <- 1; pc <- 4"), ["0: rd is not an array"]);
    }

    /// A context like a device's read handler: `offset` to read, `value`
    /// to assign, and an array; no memory, nothing read after it is written.
    fn device_like() -> Context {
        let name = |n: &str, array: bool, read: bool, write: bool| Name {
            name: n.into(),
            array,
            read: if read { Ok(()) } else { Err(format!("{n} cannot be read")) },
            write: if write { Ok(()) } else { Err(format!("{n} cannot be assigned")) },
        };
        Context {
            word_bits: 32,
            names: vec![
                name("offset", false, true, false),
                name("value", false, false, true),
                name("bytes", true, true, true),
            ],
            required: vec!["value".into()],
            memory: false,
            no_read_after_write: true,
        }
    }

    fn device_errs(src: &str) -> Vec<String> {
        check(&device_like(), &parse(src).unwrap()).iter().map(|e| format!("{}: {}", e.pos, e.msg)).collect()
    }

    #[test]
    fn contexts_define_names_and_rights() {
        assert_eq!(device_errs("value <- bytes[offset]"), Vec::<String>::new());
        assert_eq!(device_errs("offset <- 1; value <- 0"), ["0: offset cannot be assigned"]);
        assert_eq!(device_errs("value <- value"), ["9: value cannot be read"]);
        assert_eq!(device_errs("bytes[0] <- 1"), ["0: value is not assigned on every path"]);
        assert_eq!(device_errs("value <- mem8[0]"), ["9: memory cannot be used here"]);
    }

    #[test]
    fn arrays_are_used_through_an_index() {
        assert_eq!(device_errs("value <- bytes"), ["9: bytes is an array; use an element, bytes[...]"]);
        assert_eq!(device_errs("value <- offset[0]"), ["9: offset is not an array"]);
    }

    #[test]
    fn nothing_is_read_after_it_is_written_where_the_context_says_so() {
        let errs = device_errs("bytes[offset] <- 1; value <- bytes[0]");
        assert_eq!(errs, ["29: bytes is read after it was assigned"]);
    }

    #[test]
    fn literals_fit_in_a_word() {
        assert_eq!(errs("N", "pc <- 0x100000000"), ["6: 0x100000000 does not fit in a 32-bit word"]);
    }
}
