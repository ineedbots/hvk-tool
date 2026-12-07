//! Raw opcode variants from the pinned T6 reference. Never normalize during I/O.
use crate::{Error, Result};

/// Physical opcode names indexed by the seven-bit serialized opcode.
pub const NAMES: [&str; 77] = [
    "GETFIELD",
    "TEST",
    "CALL_I",
    "CALL_C",
    "EQ",
    "EQ_BK",
    "GETGLOBAL",
    "MOVE",
    "SELF",
    "RETURN",
    "GETTABLE_S",
    "GETTABLE_N",
    "GETTABLE",
    "LOADBOOL",
    "TFORLOOP",
    "SETFIELD",
    "SETTABLE_S",
    "SETTABLE_S_BK",
    "SETTABLE_N",
    "SETTABLE_N_BK",
    "SETTABLE",
    "SETTABLE_BK",
    "TAILCALL_I",
    "TAILCALL_C",
    "TAILCALL_M",
    "LOADK",
    "LOADNIL",
    "SETGLOBAL",
    "JMP",
    "CALL_M",
    "CALL",
    "INTRINSIC_INDEX",
    "INTRINSIC_NEWINDEX",
    "INTRINSIC_SELF",
    "INTRINSIC_INDEX_LITERAL",
    "INTRINSIC_NEWINDEX_LITERAL",
    "INTRINSIC_SELF_LITERAL",
    "TAILCALL",
    "GETUPVAL",
    "SETUPVAL",
    "ADD",
    "ADD_BK",
    "SUB",
    "SUB_BK",
    "MUL",
    "MUL_BK",
    "DIV",
    "DIV_BK",
    "MOD",
    "MOD_BK",
    "POW",
    "POW_BK",
    "NEWTABLE",
    "UNM",
    "NOT",
    "LEN",
    "LT",
    "LT_BK",
    "LE",
    "LE_BK",
    "CONCAT",
    "TESTSET",
    "FORPREP",
    "FORLOOP",
    "SETLIST",
    "CLOSE",
    "CLOSURE",
    "VARARG",
    "TAILCALL_I_R1",
    "CALL_I_R1",
    "SETUPVAL_R1",
    "TEST_R1",
    "NOT_R1",
    "GETFIELD_R1",
    "SETFIELD_R1",
    "NEWSTRUCT",
    "DATA",
];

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
        6 | 25 | 27 | 66 | 76 => Mode::Abx,
        28 | 62 | 63 => Mode::Asbx,
        _ => Mode::Abc,
    }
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
