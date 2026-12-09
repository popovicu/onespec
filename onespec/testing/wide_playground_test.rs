//! The playground reports when each level output changes, at the step that
//! changed it.

use wide_playground::{Mode, report};

#[test]
fn reports_when_levels_change() {
    // x15 reads all ones, so x15 + 0xab is 0xaa.
    let out = report(
        Mode::Assembly,
        "lui x1, 0x40\nadd x1, x1, 0x30\nadd x2, x15, 0xab\nsb x2, 0(x1)\nsb x2, 0(x1)\nadd x2, x15, 0x56\nsb x2, 0(x1)\nend: jmp end",
    );
    assert!(out.starts_with("halted after "), "{out}");
    assert!(out.contains("gpio.outputs = 0xaa at step 4\n"), "{out}");
    // Writing the same value again changes nothing.
    assert!(!out.contains("at step 5"), "{out}");
    assert!(out.contains("gpio.outputs = 0x55 at step 7\n"), "{out}");
}
