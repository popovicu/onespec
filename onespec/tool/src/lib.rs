//! The OneSpec tool: checks a spec and generates artifacts from it.

pub mod check;
pub mod check_system;
pub mod emit;
pub mod flash;
pub mod sem;
pub mod spec;
pub mod system;

#[cfg(test)]
mod testing;
