//! Raw opcode variants from the pinned T6 reference. Never normalize during I/O.
use crate::{Error, Result};

macro_rules! opcodes {
    ($($name:ident = $value:literal),+ $(,)?) => {
        $(
            #[doc = concat!("Physical `", stringify!($name), "` opcode.")]
            pub const $name: u8 = $value;
        )+
        /// Physical opcode names indexed by the seven-bit serialized opcode.
        pub const NAMES: [&str; 77] = {
            let mut names = [""; 77];
            $(names[$value] = stringify!($name);)+
            names
        };
    };
}

// Keep physical values explicit: the serialized instruction set is an ABI.
opcodes! {
    GETFIELD = 0,
    TEST = 1,
    CALL_I = 2,
    CALL_C = 3,
    EQ = 4,
    EQ_BK = 5,
    GETGLOBAL = 6,
    MOVE = 7,
    SELF = 8,
    RETURN = 9,
    GETTABLE_S = 10,
    GETTABLE_N = 11,
    GETTABLE = 12,
    LOADBOOL = 13,
    TFORLOOP = 14,
    SETFIELD = 15,
    SETTABLE_S = 16,
    SETTABLE_S_BK = 17,
    SETTABLE_N = 18,
    SETTABLE_N_BK = 19,
    SETTABLE = 20,
    SETTABLE_BK = 21,
    TAILCALL_I = 22,
    TAILCALL_C = 23,
    TAILCALL_M = 24,
    LOADK = 25,
    LOADNIL = 26,
    SETGLOBAL = 27,
    JMP = 28,
    CALL_M = 29,
    CALL = 30,
    INTRINSIC_INDEX = 31,
    INTRINSIC_NEWINDEX = 32,
    INTRINSIC_SELF = 33,
    INTRINSIC_INDEX_LITERAL = 34,
    INTRINSIC_NEWINDEX_LITERAL = 35,
    INTRINSIC_SELF_LITERAL = 36,
    TAILCALL = 37,
    GETUPVAL = 38,
    SETUPVAL = 39,
    ADD = 40,
    ADD_BK = 41,
    SUB = 42,
    SUB_BK = 43,
    MUL = 44,
    MUL_BK = 45,
    DIV = 46,
    DIV_BK = 47,
    MOD = 48,
    MOD_BK = 49,
    POW = 50,
    POW_BK = 51,
    NEWTABLE = 52,
    UNM = 53,
    NOT = 54,
    LEN = 55,
    LT = 56,
    LT_BK = 57,
    LE = 58,
    LE_BK = 59,
    CONCAT = 60,
    TESTSET = 61,
    FORPREP = 62,
    FORLOOP = 63,
    SETLIST = 64,
    CLOSE = 65,
    CLOSURE = 66,
    VARARG = 67,
    TAILCALL_I_R1 = 68,
    CALL_I_R1 = 69,
    SETUPVAL_R1 = 70,
    TEST_R1 = 71,
    NOT_R1 = 72,
    GETFIELD_R1 = 73,
    SETFIELD_R1 = 74,
    NEWSTRUCT = 75,
    DATA = 76,
}

/// How the raw B/C instruction bits are interpreted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Separate 8-bit B and 9-bit C fields.
    Abc,
    /// Combined unsigned 17-bit Bx field.
    Abx,
    /// Combined Bx interpreted as an offset biased by 65535.
    Asbx,
}

/// Return the operand layout for an opcode. Unlisted values default to ABC;
/// this helper does not establish that an opcode is supported.
pub fn mode(op: u8) -> Mode {
    match op {
        GETGLOBAL | LOADK | SETGLOBAL | CLOSURE | DATA => Mode::Abx,
        JMP | FORPREP | FORLOOP => Mode::Asbx,
        _ => Mode::Abc,
    }
}

/// Whether the physical opcode stores the RK-B constant flag in its variant.
pub const fn is_bk(op: u8) -> bool {
    matches!(
        op,
        EQ_BK
            | SETTABLE_S_BK
            | SETTABLE_N_BK
            | SETTABLE_BK
            | ADD_BK
            | SUB_BK
            | MUL_BK
            | DIV_BK
            | MOD_BK
            | POW_BK
            | LT_BK
            | LE_BK
    )
}

/// Whether the physical opcode is a tail-call variant.
pub const fn is_tail_call(op: u8) -> bool {
    matches!(
        op,
        TAILCALL_I | TAILCALL_C | TAILCALL_M | TAILCALL | TAILCALL_I_R1
    )
}

/// Whether the physical opcode is a call, including tail-call variants.
pub const fn is_call(op: u8) -> bool {
    matches!(op, CALL_I | CALL_C | CALL_M | CALL | CALL_I_R1) || is_tail_call(op)
}

/// A logical raw instruction word, independent of serialized byte order.
/// Construction preserves all bits and does not validate opcode semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instruction(pub u32);
impl Instruction {
    /// Return the seven-bit physical opcode (bits 25..31).
    pub fn opcode(self) -> u8 {
        (self.0 >> 25) as u8
    }
    /// Return the eight-bit A field (bits 0..7).
    pub fn a(self) -> u8 {
        self.0 as u8
    }
    /// Physical B bits only; BK is preserved in the opcode name.
    pub fn b(self) -> u8 {
        (self.0 >> 17) as u8
    }
    /// Return the nine-bit C field (bits 8..16), including any RK constant flag.
    pub fn c(self) -> u16 {
        ((self.0 >> 8) & 511) as u16
    }
    /// Return the combined unsigned 17-bit Bx field (bits 8..24).
    pub fn bx(self) -> u32 {
        (self.0 >> 8) & 0x1ffff
    }
    /// Return the signed displacement `Bx - 65535`.
    pub fn sbx(self) -> i32 {
        self.bx() as i32 - 0xffff
    }
    /// Encode physical ABC fields, rejecting opcodes over 127 and C over 511.
    /// Opcode support, operand roles and register references are not checked.
    pub fn abc(op: u8, a: u8, b: u8, c: u16) -> Result<Self> {
        if op > 127 || c > 511 {
            return Err(Error::new("opcode/operand out of range"));
        }
        Ok(Self(
            (u32::from(op) << 25) | u32::from(a) | (u32::from(b) << 17) | (u32::from(c) << 8),
        ))
    }
    /// Encode physical ABx fields, rejecting opcodes over 127 and Bx over 131071.
    /// For signed displacements, pass the biased value `offset + 65535`.
    pub fn abx(op: u8, a: u8, bx: u32) -> Result<Self> {
        if op > 127 || bx > 0x1ffff {
            return Err(Error::new("opcode/Bx out of range"));
        }
        Ok(Self((u32::from(op) << 25) | u32::from(a) | (bx << 8)))
    }
}

/// Physical T7 opcode identities. Keep these separate from compiler IR and semantic IDs.
pub mod t7 {
    /// Number of bitwise variants inserted before T6 CONCAT.
    pub const INSERTED_BITWISE: u8 = 8;
    /// Physical T7 `SHIFT_LEFT` instruction.
    pub const SHIFT_LEFT: u8 = 60;
    /// Physical T7 `SHIFT_LEFT_BK` instruction.
    pub const SHIFT_LEFT_BK: u8 = 61;
    /// Physical T7 `SHIFT_RIGHT` instruction.
    pub const SHIFT_RIGHT: u8 = 62;
    /// Physical T7 `SHIFT_RIGHT_BK` instruction.
    pub const SHIFT_RIGHT_BK: u8 = 63;
    /// Physical T7 `BITWISE_AND` instruction.
    pub const BITWISE_AND: u8 = 64;
    /// Physical T7 `BITWISE_AND_BK` instruction.
    pub const BITWISE_AND_BK: u8 = 65;
    /// Physical T7 `BITWISE_OR` instruction.
    pub const BITWISE_OR: u8 = 66;
    /// Physical T7 `BITWISE_OR_BK` instruction.
    pub const BITWISE_OR_BK: u8 = 67;
    /// Physical T7 `CONCAT` instruction.
    pub const CONCAT: u8 = 68;
    /// Physical T7 `TESTSET` instruction.
    pub const TESTSET: u8 = 69;
    /// Physical T7 `FORPREP` instruction.
    pub const FORPREP: u8 = 70;
    /// Physical T7 `FORLOOP` instruction.
    pub const FORLOOP: u8 = 71;
    /// Physical T7 `SETLIST` instruction.
    pub const SETLIST: u8 = 72;
    /// Physical T7 `CLOSE` instruction.
    pub const CLOSE: u8 = 73;
    /// Physical T7 `CLOSURE` instruction.
    pub const CLOSURE: u8 = 74;
    /// Physical T7 `VARARG` instruction.
    pub const VARARG: u8 = 75;
    /// Physical T7 `TAILCALL_I_R1` instruction.
    pub const TAILCALL_I_R1: u8 = 76;
    /// Physical T7 `CALL_I_R1` instruction.
    pub const CALL_I_R1: u8 = 77;
    /// Physical T7 `SETUPVAL_R1` instruction.
    pub const SETUPVAL_R1: u8 = 78;
    /// Physical T7 `TEST_R1` instruction.
    pub const TEST_R1: u8 = 79;
    /// Physical T7 `NOT_R1` instruction.
    pub const NOT_R1: u8 = 80;
    /// Physical T7 `GETFIELD_R1` instruction.
    pub const GETFIELD_R1: u8 = 81;
    /// Physical T7 `SETFIELD_R1` instruction.
    pub const SETFIELD_R1: u8 = 82;
    /// Physical T7 `NEWSTRUCT` instruction.
    pub const NEWSTRUCT: u8 = 83;
    /// Physical T7 `DATA` instruction.
    pub const DATA: u8 = 84;
    /// Physical T7 `SETSLOTN` instruction.
    pub const SETSLOTN: u8 = 85;
    /// Physical T7 `SETSLOTI` instruction.
    pub const SETSLOTI: u8 = 86;
    /// Physical T7 `SETSLOT` instruction.
    pub const SETSLOT: u8 = 87;
    /// Physical T7 `SETSLOTS` instruction.
    pub const SETSLOTS: u8 = 88;
    /// Physical T7 `SETSLOTMT` instruction.
    pub const SETSLOTMT: u8 = 89;
    /// Physical T7 `CHECKTYPE` instruction.
    pub const CHECKTYPE: u8 = 90;
    /// Physical T7 `CHECKTYPES` instruction.
    pub const CHECKTYPES: u8 = 91;
    /// Physical T7 `GETSLOT` instruction.
    pub const GETSLOT: u8 = 92;
    /// Physical T7 `GETSLOTMT` instruction.
    pub const GETSLOTMT: u8 = 93;
    /// Physical T7 `SELFSLOT` instruction.
    pub const SELFSLOT: u8 = 94;
    /// Physical T7 `SELFSLOTMT` instruction.
    pub const SELFSLOTMT: u8 = 95;
    /// Physical T7 `GETFIELD_MM` instruction.
    pub const GETFIELD_MM: u8 = 96;
    /// Physical T7 `CHECKTYPE_D` instruction.
    pub const CHECKTYPE_D: u8 = 97;
    /// Physical T7 `GETSLOT_D` instruction.
    pub const GETSLOT_D: u8 = 98;
    /// Physical T7 `GETGLOBAL_MEM` instruction.
    pub const GETGLOBAL_MEM: u8 = 99;

    /// Whether a physical T7 instruction is one of the eight bitwise variants.
    pub const fn is_bitwise(op: u8) -> bool {
        op >= SHIFT_LEFT && op <= BITWISE_OR_BK
    }

    /// Encode a supported shared T6 identity as a physical T7 instruction.
    /// Structure/intrinsic instructions have no compiler mapping.
    pub const fn from_common(op: u8) -> Option<u8> {
        match op {
            0..=30 | 37..=59 => Some(op),
            60..=74 | 76 => Some(op + INSERTED_BITWISE),
            _ => None,
        }
    }
}

/// Physical T7 PC opcode names. The table covers the shipping dispatch range, including
/// entries routed to its unsupported handler. Later unverified opcodes stay raw words.
pub const T7_NAMES: [&str; 100] = {
    let mut names = [""; 100];
    let mut i = 0;
    while i < 60 {
        names[i] = NAMES[i];
        i += 1;
    }
    names[t7::SHIFT_LEFT as usize] = "SHIFT_LEFT";
    names[t7::SHIFT_LEFT_BK as usize] = "SHIFT_LEFT_BK";
    names[t7::SHIFT_RIGHT as usize] = "SHIFT_RIGHT";
    names[t7::SHIFT_RIGHT_BK as usize] = "SHIFT_RIGHT_BK";
    names[t7::BITWISE_AND as usize] = "BITWISE_AND";
    names[t7::BITWISE_AND_BK as usize] = "BITWISE_AND_BK";
    names[t7::BITWISE_OR as usize] = "BITWISE_OR";
    names[t7::BITWISE_OR_BK as usize] = "BITWISE_OR_BK";
    i = 60;
    while i < 77 {
        names[i + t7::INSERTED_BITWISE as usize] = NAMES[i];
        i += 1;
    }
    names[t7::SETSLOTN as usize] = "SETSLOTN";
    names[t7::SETSLOTI as usize] = "SETSLOTI";
    names[t7::SETSLOT as usize] = "SETSLOT";
    names[t7::SETSLOTS as usize] = "SETSLOTS";
    names[t7::SETSLOTMT as usize] = "SETSLOTMT";
    names[t7::CHECKTYPE as usize] = "CHECKTYPE";
    names[t7::CHECKTYPES as usize] = "CHECKTYPES";
    names[t7::GETSLOT as usize] = "GETSLOT";
    names[t7::GETSLOTMT as usize] = "GETSLOTMT";
    names[t7::SELFSLOT as usize] = "SELFSLOT";
    names[t7::SELFSLOTMT as usize] = "SELFSLOTMT";
    names[t7::GETFIELD_MM as usize] = "GETFIELD_MM";
    names[t7::CHECKTYPE_D as usize] = "CHECKTYPE_D";
    names[t7::GETSLOT_D as usize] = "GETSLOT_D";
    names[t7::GETGLOBAL_MEM as usize] = "GETGLOBAL_MEM";
    names
};

/// Physical names for a specific bytecode generation. Unknown words are retained.
pub fn names_for_target(target: super::Target) -> &'static [&'static str] {
    if target.generation() == crate::bytecode::Generation::T7 {
        &T7_NAMES
    } else {
        &NAMES
    }
}

/// Physical operand layout for a specific bytecode generation.
/// T7 inserts eight ABC bitwise variants before the T6 CONCAT opcode.
pub fn mode_for_target(op: u8, target: super::Target) -> Mode {
    if target.generation() == crate::bytecode::Generation::T7 {
        match op {
            0..=59 => mode(op),
            t7::CONCAT..=t7::DATA => mode(op - t7::INSERTED_BITWISE),
            t7::GETGLOBAL_MEM => Mode::Abx,
            _ => Mode::Abc,
        }
    } else {
        mode(op)
    }
}

/// Return the T6 opcode with the shared operand/analysis semantics, when known.
/// This is an analysis view only: callers must retain the original raw word.
/// Disabled T7 structure/intrinsic operations have no supported mapping.
pub(crate) fn common_opcode(op: u8, target: super::Target) -> Option<u8> {
    if target.generation() != crate::bytecode::Generation::T7 {
        return (usize::from(op) < NAMES.len()).then_some(op);
    }
    match op {
        0..=30 | 37..=59 => Some(op),
        t7::CONCAT..=t7::SETFIELD_R1 | t7::DATA => Some(op - t7::INSERTED_BITWISE),
        t7::GETFIELD_MM => Some(GETFIELD),
        t7::GETGLOBAL_MEM => Some(GETGLOBAL),
        _ => None,
    }
}

/// Whether an RK-B constant is carried by this target's physical opcode.
pub fn is_bk_for_target(op: u8, target: super::Target) -> bool {
    if target.generation() == crate::bytecode::Generation::T7 && t7::is_bitwise(op) {
        return op % 2 == 1;
    }
    common_opcode(op, target).is_some_and(is_bk)
}

#[cfg(test)]
mod generation_mapping_tests {
    use super::*;
    #[test]
    fn supported_common_mapping_is_the_inverse_of_t7_encoding() {
        for common in 0..NAMES.len() as u8 {
            if let Some(physical) = t7::from_common(common) {
                assert_eq!(
                    common_opcode(physical, super::super::Target::T7Pc),
                    Some(common)
                );
                assert_eq!(physical, if common < 60 { common } else { common + 8 });
                assert_eq!(
                    mode_for_target(physical, super::super::Target::T7Pc),
                    mode(common)
                );
            }
        }
        for physical in t7::SHIFT_LEFT..=t7::BITWISE_OR_BK {
            assert!(t7::is_bitwise(physical));
            assert_eq!(
                is_bk_for_target(physical, super::super::Target::T7Pc),
                physical % 2 == 1
            );
        }
    }
}
