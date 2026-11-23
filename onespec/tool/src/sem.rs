//! The semantics language: what an instruction does, as a string such as
//! "rd <- rs1 + imm; pc <- pc + 2".

pub mod ast;
pub mod check;
pub mod json;
pub mod labels;
pub mod parse;

pub use onespec_expr::Error;
