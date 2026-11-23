//! The intermediate form: each function as operations on a stack of words.
//! An ISA implements each operation once (a recipe), and the interpreter
//! runs them directly, so the two can be compared.
//!
//! Operations take their operands from the top of the stack and push their
//! result. In the descriptions, `a` is the value below the top and `b` the
//! top: `Sub` computes `a - b`.

use crate::ast::Elem;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Op {
    /// Pushes a constant.
    Const(u64),
    /// Pushes the address of the byte `offset` into the function's frame.
    Frame(u64),
    /// Replaces an address with what is there, zero-extended to a word.
    Load(Elem),
    /// Stores `b` at the address `a`, keeping the low bits that fit; pops both.
    Store(Elem),
    Add,
    Sub,
    And,
    Or,
    Xor,
    /// Shifts left; by the word width or more gives 0.
    Shl,
    /// Shifts right, filling with zeros; by the word width or more gives 0.
    ShrU,
    /// Shifts right, copying the sign bit.
    ShrS,
    /// 1 if `a == b`, else 0.
    Eq,
    /// 1 if `a < b` as signed numbers, else 0.
    LtS,
    /// 1 if `a < b` as unsigned numbers, else 0.
    LtU,
    /// Exchanges the top two values.
    Swap,
    /// Pops a value.
    Drop,
    Label(u32),
    Jump(u32),
    /// Pops a value; jumps if it is 0.
    JumpIfZero(u32),
    /// Pops the arguments (the first pushed first) into the callee's first
    /// frame slots, runs it, and pushes what it returns.
    Call(String, usize),
    /// Pops a value and returns it.
    Return,
    /// Pushes the address of a global.
    Global(String),
}

/// A whole program: its functions, and the data its globals hold.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Program {
    pub functions: Vec<Function>,
    pub globals: Vec<Global>,
    /// The function that runs when the program is interrupted, if any.
    pub interrupt: Option<String>,
}

/// A global: a variable, or a string's bytes. Names of strings are
/// numbers, so they never clash with a variable's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Global {
    pub name: String,
    pub data: Vec<Datum>,
}

/// What a global holds, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Datum {
    Word(u64),
    /// The address of another global.
    Address(String),
    Bytes(Vec<u8>),
    /// This many zero bytes.
    Zero(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    pub name: String,
    /// Parameters, which arrive in the frame's first words.
    pub params: usize,
    /// Bytes of frame: every local and array.
    pub frame: u64,
    pub body: Vec<Op>,
}
