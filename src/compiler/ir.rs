//! Private bitwise instructions in the shared T6 allocator's instruction words.
//! These eight IDs follow the T6 table and are never serialized directly.
use crate::bytecode::opcode::{self, t7};
pub(super) const SHIFT_LEFT: u8 = (opcode::NAMES.len() as u8 + 1) & !1;
pub(super) const SHIFT_RIGHT: u8 = SHIFT_LEFT + 2;
pub(super) const BITWISE_AND: u8 = SHIFT_LEFT + 4;
pub(super) const BITWISE_OR: u8 = SHIFT_LEFT + 6;
pub(super) const fn lower_bitwise(op: u8) -> Option<u8> {
    if op >= SHIFT_LEFT && op <= BITWISE_OR + 1 {
        Some(t7::SHIFT_LEFT + (op - SHIFT_LEFT))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bitwise_ir_lowers_to_each_independent_physical_variant() {
        assert_eq!(SHIFT_LEFT % 2, 0);
        for (base, physical) in [
            (SHIFT_LEFT, 60),
            (SHIFT_RIGHT, 62),
            (BITWISE_AND, 64),
            (BITWISE_OR, 66),
        ] {
            for bk in 0..=1 {
                assert_eq!(lower_bitwise(base + bk), Some(physical + bk));
                assert!(t7::from_common(base + bk).is_none());
            }
        }
        assert_eq!(lower_bitwise(opcode::CONCAT), None);
    }
}
