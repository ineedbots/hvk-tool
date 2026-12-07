//! Stripped T6 PC, Xbox 360 and PS4 format 13; see docs/bytecode.md.
mod codec;
pub mod compare;
pub mod opcode;
pub(crate) use codec::write_with_auto_padding;
pub use codec::{read, write};

pub const HEADER: [u8; 14] = [0x1b, b'L', b'u', b'a', 0x51, 13, 1, 4, 4, 4, 4, 0, 0, 0];
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_DEPTH: usize = 128;
/// Shared budget for type entries, instruction words, constants and child nodes.
pub const MAX_ITEMS: usize = 1_000_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeEntry {
    pub id: u32,
    /// Serialized bytes, including the terminating NUL.
    pub name: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Constant {
    Nil,
    /// Preserve the serialized byte, rather than normalizing nonzero to true.
    Boolean(u8),
    LightUserData(u64),
    /// IEEE-754 float32 bits; no host float conversion on the I/O path.
    Number(u32),
    /// None is a zero-length serialized string; Some includes its trailing NUL.
    String(Option<Vec<u8>>),
    Ui64(u64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prototype {
    pub upvalues: u32,
    pub parameters: u32,
    pub vararg: u8,
    pub max_stack: u32,
    pub code_padding: Vec<u8>,
    pub code: Vec<u32>,
    pub constants: Vec<Constant>,
    pub hash: Option<u32>,
    pub children: Vec<Prototype>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub target: Target,
    pub types: Vec<TypeEntry>,
    pub main: Prototype,
}

/// T6 serialized platform profile. Instruction words use the same logical fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Target {
    #[default]
    Pc,
    Xbox360,
    Ps4,
}
impl Target {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pc => "t6-pc",
            Self::Xbox360 => "t6-xbox360",
            Self::Ps4 => "t6-ps4",
        }
    }
    pub fn header(self) -> [u8; 14] {
        let mut header = HEADER;
        if self == Self::Xbox360 {
            header[6] = 0;
        }
        if self == Self::Ps4 {
            header[8] = 8;
        }
        header
    }
    pub fn size_width(self) -> usize {
        if self == Self::Ps4 { 8 } else { 4 }
    }
    pub fn parse(name: &str) -> crate::Result<Self> {
        match name {
            "t6-pc" => Ok(Self::Pc),
            "t6-xbox360" => Ok(Self::Xbox360),
            "t6-ps4" => Ok(Self::Ps4),
            _ => Err(crate::Error::new("unsupported T6 target")),
        }
    }
}
