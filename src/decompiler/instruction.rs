//! Semantic opcode normalization from HksOp.cs. Raw instruction bits stay intact.
use crate::{Error, Result, bytecode::opcode::Instruction as Raw};

/// Semantic operation after normalizing physical opcode variants.
/// Discriminants follow the reference operation IDs, not a dense opcode table.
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
    /// Rejects unsupported opcodes; register/constant references need analysis.
    pub fn decode(raw: u32) -> Result<Self> {
        use Op::*;
        let i = Raw(raw);
        let op = match i.opcode() {
            0 | 73 => GetField,
            1 | 71 => Test,
            2 | 3 | 29 | 30 | 69 => Call,
            4 | 5 => Eq,
            6 => GetGlobal,
            7 => Move,
            8 => SelfOp,
            9 => Return,
            10..=12 => GetTable,
            13 => LoadBool,
            14 => TForLoop,
            15 | 74 => SetField,
            16..=21 => SetTable,
            22..=24 | 37 | 68 => TailCall,
            25 => LoadK,
            26 => LoadNil,
            27 => SetGlobal,
            28 => Jump,
            31 => IntrinsicIndex,
            32 => IntrinsicNewIndex,
            33 => IntrinsicSelf,
            34 => IntrinsicIndexLiteral,
            35 => IntrinsicNewIndexLiteral,
            36 => IntrinsicSelfLiteral,
            38 => GetUpvalue,
            39 | 70 => SetUpvalue,
            40 | 41 => Add,
            42 | 43 => Sub,
            44 | 45 => Mul,
            46 | 47 => Div,
            48 | 49 => Mod,
            50 | 51 => Pow,
            52 => NewTable,
            53 => Unm,
            54 | 72 => Not,
            55 => Len,
            56 | 57 => Lt,
            58 | 59 => Le,
            60 => Concat,
            61 => TestSet,
            62 => ForPrep,
            63 => ForLoop,
            64 => SetList,
            65 => Close,
            66 => Closure,
            67 => Vararg,
            75 => NewStruct,
            76 => Data,
            op => return Err(Error::new(format!("unknown T6 opcode {op}"))),
        };
        let rk_b = matches!(
            op,
            Eq | Lt | Le | Add | Sub | Mul | Div | Mod | Pow | SetTable
        );
        Ok(Self {
            raw,
            raw_opcode: i.opcode(),
            op,
            a: u16::from(i.a()),
            b: u16::from(i.b())
                | if rk_b {
                    u16::from(i.opcode() & 1) << 8
                } else {
                    0
                },
            c: i.c(),
            bx: i.bx(),
            sbx: i.sbx(),
        })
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
