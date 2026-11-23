//! The crate root of a system's generated crate.

use super::rust::{doc, header};
use crate::system::System;

pub fn emit(system: &System) -> Result<String, String> {
    let mut o = header(&system.name, "system.");
    if !system.doc.is_empty() {
        o = o.replacen("\n//!\n", &format!("\n//!\n{}//!\n", doc("", "//!", &system.doc)), 1);
    }
    o += "#![no_std]\n\nextern crate alloc;\n\npub mod system;\n\npub use system::{Devices, System};\n";
    Ok(o)
}
