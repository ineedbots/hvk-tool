//! Stripped T6 format 13 and T7/T8 format 14 chunks; see docs/bytecode.md.
mod codec;
/// Field-level diagnostics for differential and round-trip comparisons.
pub mod compare;
/// Raw instruction bit fields and opcode names.
pub mod opcode;
pub(crate) use codec::{initialize_padding, write_with_auto_padding};
pub use codec::{read, read_for_target, write};

/// Canonical PC header; use [`Target::header`] for another platform.
pub const HEADER: [u8; 14] = [0x1b, b'L', b'u', b'a', 0x51, 13, 1, 4, 4, 4, 4, 0, 0, 0];
/// Maximum supported binary or source size, in bytes (64 MiB).
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
/// Exclusive upper bound on nested prototype depth during binary I/O.
pub const MAX_DEPTH: usize = 128;
/// Shared budget for type entries, instruction words, constants and child nodes.
pub const MAX_ITEMS: usize = 1_000_000;

/// An ordered serialized type-table entry, preserved without normalization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeEntry {
    /// Serialized type identifier.
    pub id: u32,
    /// Serialized bytes, including the terminating NUL.
    pub name: Vec<u8>,
}

/// A constant payload with exact serialized bits and byte strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Constant {
    /// Lua nil; has no payload.
    Nil,
    /// Preserve the serialized byte, rather than normalizing nonzero to true.
    Boolean(u8),
    /// Address-sized integer: u32 on PC/Xbox 360 and u64 on PS4/PC64/PS5.
    /// Writing an out-of-range value to a 32-bit target fails.
    LightUserData(u64),
    /// IEEE-754 float32 bits; no host float conversion on the I/O path.
    Number(u32),
    /// None is a zero-length serialized string; Some includes its trailing NUL.
    String(Option<Vec<u8>>),
    /// Exact 64-bit integer payload, independent of target address width.
    Ui64(u64),
    /// T8 serialized tag 13: exact 64-bit XHash payload.
    XHash(u64),
}

/// A function prototype and its nested functions in serialized order.
/// Instruction words are logical u32 values; the codec handles target byte order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prototype {
    /// Number of captured variables.
    pub upvalues: u32,
    /// Number of fixed parameters.
    pub parameters: u32,
    /// Raw vararg flags, preserved without normalization.
    pub vararg: u8,
    /// Register count required by this function.
    pub max_stack: u32,
    /// Exact bytes aligning code to a four-byte absolute file position.
    /// Structural edits can invalidate this length; use editable assembly to recalculate it.
    pub code_padding: Vec<u8>,
    /// Raw instruction words, including embedded DATA words.
    pub code: Vec<u32>,
    /// Constant pool in its original index order.
    pub constants: Vec<Constant>,
    /// Optional stripped function hash; absence differs from a zero hash.
    pub hash: Option<u32>,
    /// Child prototypes referenced by closure instructions.
    pub children: Vec<Prototype>,
}

/// A complete stripped chunk, including its serialization platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// Platform profile used when writing this chunk.
    pub target: Target,
    /// Ordered type table from the chunk header.
    pub types: Vec<TypeEntry>,
    /// Top-level function prototype.
    pub main: Prototype,
}

impl Chunk {
    /// List every platform consistent with the wire format and the main hash
    /// for the supplied logical path. Returns an empty list for a missing or
    /// mismatched hash. Identical profiles and hash collisions remain ambiguous.
    /// Use this after [`read`] when the original platform is unknown.
    pub fn matching_targets(&self, chunk_path: &str) -> crate::Result<Vec<Target>> {
        use clap::ValueEnum;
        let identity = crate::hash::source_identity(chunk_path)?;
        let Some(hash) = self.main.hash else {
            return Ok(Vec::new());
        };
        Ok(Target::value_variants()
            .iter()
            .copied()
            .filter(|&target| {
                target.header() == self.target.header()
                    && target.generation() == self.target.generation()
                    && crate::hash::function_hash_for_target(
                        &identity,
                        Some("(main chunk)"),
                        target,
                    ) == hash
            })
            .collect())
    }
}

/// Instruction-set generation, independent of the platform ABI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Generation {
    /// Original T6 instruction set and source hashing rules.
    T6,
    /// T7 instruction set with bitwise operations; hashing depends on platform.
    T7,
    /// T8 instruction family with 64-bit XHash constants.
    T8,
}
impl Generation {
    /// Whether this generation uses the format-14 instruction family and bitwise syntax.
    pub const fn has_bitwise(self) -> bool {
        matches!(self, Self::T7 | Self::T8)
    }
}

impl Target {
    /// Select instruction and syntax rules independently of serialization width.
    pub const fn generation(self) -> Generation {
        match self {
            Self::T8Pc | Self::T8Ps4 => Generation::T8,
            Self::T7Pc | Self::T7Ps4 | Self::T7Ps4Hash2 => Generation::T7,
            _ => Generation::T6,
        }
    }
}

macro_rules! targets {
    ($($(#[$meta:meta])* $variant:ident = $name:literal),+ $(,)?) => {
        /// Serialized game/platform profile. Instruction words use the same logical fields.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
        pub enum Target {
            $(
                $(#[$meta])*
                #[value(name = $name)]
                $variant,
            )+
        }
        impl Target {
            /// Return the canonical target name used by the CLI and `.hvka` directives.
            pub const fn name(self) -> &'static str {
                match self { $(Self::$variant => $name),+ }
            }
        }
    };
}

targets! {
    /// T6 PC: little endian, 32-bit size/address fields, float32 numbers.
    #[default]
    Pc = "t6-pc",
    /// T6 Xbox 360 (Xenon): big endian, 32-bit size/address fields, float32.
    Xbox360 = "t6-xbox360",
    /// T6 PS4 (Orbis): little endian, 64-bit size/address fields, float32.
    Ps4 = "t6-ps4",
    /// T6 PS3: big endian, 32-bit size/address fields, float32.
    Ps3 = "t6-ps3",
    /// T6 Wii U: big endian, 32-bit size/address fields, float32.
    WiiU = "t6-wiiu",
    /// T6 PC x64: little endian, 64-bit size/address fields, float32.
    Pc64 = "t6-pc64",
    /// T6 PS5: little endian, 64-bit size/address fields, float32.
    Ps5 = "t6-ps5",
    /// T7 shipping PC: format 14, little endian, 64-bit size/address fields.
    T7Pc = "t7-pc",
    /// T7 PS4: format 14, little endian, 64-bit size/address fields.
    T7Ps4 = "t7-ps4",
    /// T7 PS4 compatibility chunks using stride-two function hashes.
    T7Ps4Hash2 = "t7-ps4-hash2",
    /// T8 PS4: format 14, little endian, 64-bit sizes and XHash constants.
    T8Ps4 = "t8-ps4",
    /// T8 PC x64: format 14, little endian, 64-bit sizes and XHash constants.
    T8Pc = "t8-pc",
}
impl Target {
    /// Byte sampling stride for source/function hashes, independent of opcodes.
    pub const fn hash_stride(self) -> usize {
        match self {
            Self::T7Pc | Self::T7Ps4 | Self::T8Pc | Self::T8Ps4 => 1,
            _ => 2,
        }
    }
    /// Whether multibyte serialized fields use big-endian byte order.
    pub const fn is_big_endian(self) -> bool {
        matches!(self, Self::Xbox360 | Self::Ps3 | Self::WiiU)
    }
    /// Return the exact 14-byte stripped header (T6 format 13 or T7/T8 format 14).
    pub fn header(self) -> [u8; 14] {
        let mut header = HEADER;
        if self.is_big_endian() {
            header[6] = 0;
        }
        if self.size_width() == 8 {
            header[8] = 8;
        }
        if self.generation().has_bitwise() {
            header[5] = 14;
        }
        header
    }
    /// Return the serialized size_t/address width in bytes, not instruction width.
    pub fn size_width(self) -> usize {
        if matches!(
            self,
            Self::Ps4
                | Self::Pc64
                | Self::Ps5
                | Self::T7Pc
                | Self::T7Ps4
                | Self::T7Ps4Hash2
                | Self::T8Pc
                | Self::T8Ps4
        ) {
            8
        } else {
            4
        }
    }
    /// Parse a canonical CLI name, including `t6-pc` (x86) and `t6-pc64` (x64).
    /// Unknown names return an error; host architecture is never consulted.
    pub fn parse(name: &str) -> crate::Result<Self> {
        <Self as clap::ValueEnum>::from_str(name, false)
            .map_err(|_| crate::Error::new("unsupported HavokScript target"))
    }
}
