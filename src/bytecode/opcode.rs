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

/// Physical T7 PC opcode names. The table covers the shipping dispatch range, including
/// entries routed to its unsupported handler. Later unverified opcodes stay raw words.
pub const T7_NAMES: [&str; 100] = {
    let mut names = [""; 100];
    let mut i = 0;
    while i < 60 {
        names[i] = NAMES[i];
        i += 1;
    }
    names[60] = "SHIFT_LEFT";
    names[61] = "SHIFT_LEFT_BK";
    names[62] = "SHIFT_RIGHT";
    names[63] = "SHIFT_RIGHT_BK";
    names[64] = "BITWISE_AND";
    names[65] = "BITWISE_AND_BK";
    names[66] = "BITWISE_OR";
    names[67] = "BITWISE_OR_BK";
    i = 60;
    while i < 77 {
        names[i + 8] = NAMES[i];
        i += 1;
    }
    names[85] = "SETSLOTN";
    names[86] = "SETSLOTI";
    names[87] = "SETSLOT";
    names[88] = "SETSLOTS";
    names[89] = "SETSLOTMT";
    names[90] = "CHECKTYPE";
    names[91] = "CHECKTYPES";
    names[92] = "GETSLOT";
    names[93] = "GETSLOTMT";
    names[94] = "SELFSLOT";
    names[95] = "SELFSLOTMT";
    names[96] = "GETFIELD_MM";
    names[97] = "CHECKTYPE_D";
    names[98] = "GETSLOT_D";
    names[99] = "GETGLOBAL_MEM";
    names
};

/// Physical names for a specific bytecode generation. Unknown words are retained.
pub fn names_for_target(target: super::Target) -> &'static [&'static str] {
    if target == super::Target::T7Pc {
        &T7_NAMES
    } else {
        &NAMES
    }
}

/// Physical operand layout for a specific bytecode generation.
/// T7 inserts eight ABC bitwise variants before the T6 CONCAT opcode.
pub fn mode_for_target(op: u8, target: super::Target) -> Mode {
    if target == super::Target::T7Pc {
        match op {
            0..=59 => mode(op),
            68..=84 => mode(op - 8),
            99 => Mode::Abx,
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
    if target != super::Target::T7Pc {
        return (usize::from(op) < NAMES.len()).then_some(op);
    }
    match op {
        0..=30 | 37..=59 => Some(op),
        68..=82 | 84 => Some(op - 8),
        96 => Some(GETFIELD),
        99 => Some(GETGLOBAL),
        _ => None,
    }
}

/// Whether an RK-B constant is carried by this target's physical opcode.
pub fn is_bk_for_target(op: u8, target: super::Target) -> bool {
    if target == super::Target::T7Pc && (60..=67).contains(&op) {
        return op % 2 == 1;
    }
    common_opcode(op, target).is_some_and(is_bk)
}
