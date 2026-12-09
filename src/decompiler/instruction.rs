//! Semantic opcode normalization from HksOp.cs. Raw instruction bits stay intact.
use crate::{
    Error, Result,
    bytecode::opcode::{self as op, Instruction as Raw},
};

/// Semantic operation after normalizing physical opcode variants.
/// Existing discriminants retain T6 reference IDs; T7-only operations add new
/// semantic IDs. These values are not a physical opcode table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Op {
    GetField = 0,
    Test = 1,
    Eq = 4,
    GetGlobal = 6,
    Move = 7,
    SelfOp = 8,
    Return = 9,
    GetTable = 12,
    LoadBool = 13,
    TForLoop = 14,
    SetField = 15,
    SetTable = 20,
    LoadK = 25,
    LoadNil = 26,
    SetGlobal = 27,
    Jump = 28,
    Call = 30,
    IntrinsicIndex = 31,
    IntrinsicNewIndex = 32,
    IntrinsicSelf = 33,
    IntrinsicIndexLiteral = 34,
    IntrinsicNewIndexLiteral = 35,
    IntrinsicSelfLiteral = 36,
    TailCall = 37,
    GetUpvalue = 38,
    SetUpvalue = 39,
    Add = 40,
    Sub = 42,
    Mul = 44,
    Div = 46,
    Mod = 48,
    Pow = 50,
    NewTable = 52,
    Unm = 53,
    Not = 54,
    Len = 55,
    Lt = 56,
    Le = 58,
    Concat = 60,
    TestSet = 61,
    ForPrep = 62,
    ForLoop = 63,
    SetList = 64,
    Close = 65,
    Closure = 66,
    Vararg = 67,
    NewStruct = 75,
    Data = 76,
    /// T7 semantic IDs; these discriminants are not physical opcode numbers.
    ShiftLeft = 100,
    ShiftRight = 101,
    BitwiseAnd = 102,
    BitwiseOr = 103,
}

/// Decoded instruction retaining raw bits alongside normalized operand fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instruction {
    /// Original logical instruction word.
    pub raw: u32,
    /// Physical opcode before variant normalization.
    pub raw_opcode: u8,
    /// Normalized semantic operation.
    pub op: Op,
    /// A register/flag field, widened for analysis.
    pub a: u16,
    /// RK B includes the constant bit carried by the raw opcode variant.
    pub b: u16,
    /// Nine-bit C operand, including its RK flag where applicable.
    pub c: u16,
    /// Combined unsigned 17-bit operand.
    pub bx: u32,
    /// Relative jump displacement, biased from Bx by 65535.
    pub sbx: i32,
}

impl Instruction {
    /// Decode and normalize a supported T6 instruction word.
    /// This compatibility API cannot infer a generation from a raw word. Use
    /// [`Self::decode_for_target`] whenever the input generation is not fixed to T6.
    /// Rejects unsupported opcodes; register/constant references need analysis.
    pub fn decode(raw: u32) -> Result<Self> {
        use Op::*;
        let i = Raw(raw);
        let op = match i.opcode() {
            op::GETFIELD | op::GETFIELD_R1 => GetField,
            op::TEST | op::TEST_R1 => Test,
            _ if op::is_tail_call(i.opcode()) => TailCall,
            _ if op::is_call(i.opcode()) => Call,
            op::EQ | op::EQ_BK => Eq,
            op::GETGLOBAL => GetGlobal,
            op::MOVE => Move,
            op::SELF => SelfOp,
            op::RETURN => Return,
            op::GETTABLE_S..=op::GETTABLE => GetTable,
            op::LOADBOOL => LoadBool,
            op::TFORLOOP => TForLoop,
            op::SETFIELD | op::SETFIELD_R1 => SetField,
            op::SETTABLE_S..=op::SETTABLE_BK => SetTable,
            op::LOADK => LoadK,
            op::LOADNIL => LoadNil,
            op::SETGLOBAL => SetGlobal,
            op::JMP => Jump,
            op::INTRINSIC_INDEX => IntrinsicIndex,
            op::INTRINSIC_NEWINDEX => IntrinsicNewIndex,
            op::INTRINSIC_SELF => IntrinsicSelf,
            op::INTRINSIC_INDEX_LITERAL => IntrinsicIndexLiteral,
            op::INTRINSIC_NEWINDEX_LITERAL => IntrinsicNewIndexLiteral,
            op::INTRINSIC_SELF_LITERAL => IntrinsicSelfLiteral,
            op::GETUPVAL => GetUpvalue,
            op::SETUPVAL | op::SETUPVAL_R1 => SetUpvalue,
            op::ADD | op::ADD_BK => Add,
            op::SUB | op::SUB_BK => Sub,
            op::MUL | op::MUL_BK => Mul,
            op::DIV | op::DIV_BK => Div,
            op::MOD | op::MOD_BK => Mod,
            op::POW | op::POW_BK => Pow,
            op::NEWTABLE => NewTable,
            op::UNM => Unm,
            op::NOT | op::NOT_R1 => Not,
            op::LEN => Len,
            op::LT | op::LT_BK => Lt,
            op::LE | op::LE_BK => Le,
            op::CONCAT => Concat,
            op::TESTSET => TestSet,
            op::FORPREP => ForPrep,
            op::FORLOOP => ForLoop,
            op::SETLIST => SetList,
            op::CLOSE => Close,
            op::CLOSURE => Closure,
            op::VARARG => Vararg,
            op::NEWSTRUCT => NewStruct,
            op::DATA => Data,
            op => return Err(Error::new(format!("unknown T6 opcode {op}"))),
        };
        Ok(Self {
            raw,
            raw_opcode: i.opcode(),
            op,
            a: u16::from(i.a()),
            b: u16::from(i.b()) | if op::is_bk(i.opcode()) { 256 } else { 0 },
            c: i.c(),
            bx: i.bx(),
            sbx: i.sbx(),
        })
    }

    /// Decode for a specific generation while retaining original physical bits.
    /// T7 bitwise variants have distinct semantic operations. Disabled structure
    /// and intrinsic opcodes are rejected rather than treated as executable code.
    pub fn decode_for_target(raw: u32, target: crate::bytecode::Target) -> Result<Self> {
        if target.generation() != crate::bytecode::Generation::T7 {
            return Self::decode(raw);
        }
        let physical = Raw(raw).opcode();
        let bitwise = match physical {
            op::t7::SHIFT_LEFT | op::t7::SHIFT_LEFT_BK => Some(Op::ShiftLeft),
            op::t7::SHIFT_RIGHT | op::t7::SHIFT_RIGHT_BK => Some(Op::ShiftRight),
            op::t7::BITWISE_AND | op::t7::BITWISE_AND_BK => Some(Op::BitwiseAnd),
            op::t7::BITWISE_OR | op::t7::BITWISE_OR_BK => Some(Op::BitwiseOr),
            _ => None,
        };
        // Bitwise operations share arithmetic operand fields, but not semantics.
        let form = if bitwise.is_some() {
            op::ADD + u8::from(op::is_bk_for_target(physical, target))
        } else {
            op::common_opcode(physical, target)
                .ok_or_else(|| Error::new(format!("unsupported T7 opcode {physical}")))?
        };
        let mut decoded = Self::decode((raw & 0x1ffffff) | (u32::from(form) << 25))?;
        if let Some(bitwise) = bitwise {
            decoded.op = bitwise;
        }
        decoded.raw = raw;
        decoded.raw_opcode = physical;
        Ok(decoded)
    }

    /// Test bit 8 of an RK operand to distinguish constants from registers.
    pub fn is_constant(value: u16) -> bool {
        value & 256 != 0
    }
    /// Extract the low eight bits of an RK operand; does not check its constant flag.
    pub fn constant_index(value: u16) -> usize {
        usize::from(value & 255)
    }
    /// Return whether this operation is a conditional comparison or Boolean test.
    pub fn is_test(self) -> bool {
        matches!(self.op, Op::Eq | Op::Lt | Op::Le | Op::Test | Op::TestSet)
    }
}
