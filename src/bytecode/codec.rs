use super::*;
use crate::{Error, Result};

struct Reader<'a> {
    target: Target,
    bytes: &'a [u8],
    pos: usize,
    items_left: usize,
}

impl<'a> Reader<'a> {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.items_left = self
            .items_left
            .checked_sub(n)
            .ok_or_else(|| Error::at(self.pos, "decoded item budget exceeded"))?;
        Ok(())
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&end| end <= self.bytes.len())
            .ok_or_else(|| Error::at(self.pos, format!("truncated input: need {n} bytes")))?;
        let bytes = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(bytes)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32> {
        let bytes = self.take(4)?.try_into().unwrap();
        Ok(if self.target.is_big_endian() {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    }
    fn size(&mut self) -> Result<u64> {
        if self.target.size_width() == 8 {
            let bytes = self.take(8)?.try_into().unwrap();
            Ok(if self.target.is_big_endian() {
                u64::from_be_bytes(bytes)
            } else {
                u64::from_le_bytes(bytes)
            })
        } else {
            Ok(u64::from(self.u32()?))
        }
    }
    fn size_count(&mut self, minimum_width: usize) -> Result<usize> {
        let at = self.pos;
        let n = self.size()?;
        if n > i32::MAX as u64 || n > ((self.bytes.len() - self.pos) / minimum_width) as u64 {
            return Err(Error::at(
                at,
                "size count exceeds remaining input or signed 32-bit range",
            ));
        }
        Ok(n as usize)
    }
    fn count(&mut self, minimum_width: usize) -> Result<usize> {
        let at = self.pos;
        let n = self.u32()? as usize;
        if n > i32::MAX as usize || n > (self.bytes.len() - self.pos) / minimum_width {
            return Err(Error::at(
                at,
                "count exceeds remaining input or signed 32-bit range",
            ));
        }
        Ok(n)
    }
    fn string(&mut self, type_name: bool) -> Result<Option<Vec<u8>>> {
        let n = if type_name {
            self.count(1)?
        } else {
            self.size_count(1)?
        };
        if n == 0 {
            return Ok(None);
        }
        let at = self.pos;
        let bytes = self.take(n)?;
        if bytes.last() != Some(&0) {
            return Err(Error::at(at, "string lacks NUL terminator"));
        }
        Ok(Some(bytes.to_vec()))
    }
    fn prototype(&mut self, depth: usize) -> Result<Prototype> {
        if depth >= MAX_DEPTH {
            return Err(Error::at(self.pos, "prototype nesting limit exceeded"));
        }
        let upvalues = self.u32()?;
        let parameters = self.u32()?;
        let vararg = self.byte()?;
        let max_stack = self.u32()?;
        if upvalues > 255 || parameters > 255 || max_stack > 255 || parameters > max_stack {
            return Err(Error::at(
                self.pos - 13,
                "invalid prototype register metadata",
            ));
        }
        let n = self.size_count(4)?;
        self.charge(n)?;
        let code_padding = self.take((4 - self.pos % 4) % 4)?.to_vec();
        let mut code = Vec::with_capacity(n);
        for _ in 0..n {
            code.push(self.u32()?);
        }
        let n = self.count(1)?;
        self.charge(n)?;
        let mut constants = Vec::new();
        for _ in 0..n {
            let at = self.pos;
            let value = match self.byte()? {
                0 => Constant::Nil,
                1 => Constant::Boolean(self.byte()?),
                2 => Constant::LightUserData(self.size()?),
                3 => Constant::Number(self.u32()?),
                4 => Constant::String(self.string(false)?),
                11 => {
                    let bytes = self.take(8)?.try_into().unwrap();
                    Constant::Ui64(if self.target.is_big_endian() {
                        u64::from_be_bytes(bytes)
                    } else {
                        u64::from_le_bytes(bytes)
                    })
                }
                13 if self.target.generation() == crate::bytecode::Generation::T8 => {
                    Constant::XHash(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
                }
                tag => return Err(Error::at(at, format!("unsupported constant tag {tag}"))),
            };
            constants.push(value);
        }
        let at = self.pos;
        let hash = match self.u32()? {
            0 => None,
            1 => Some(self.u32()?),
            marker => {
                return Err(Error::at(
                    at,
                    format!("unsupported debug layout {marker}; only stripped chunks supported"),
                ));
            }
        };
        let n = self.count(25)?;
        self.charge(n)?;
        let mut children = Vec::new();
        for _ in 0..n {
            children.push(self.prototype(depth + 1)?);
        }
        Ok(Prototype {
            upvalues,
            parameters,
            vararg,
            max_stack,
            code_padding,
            code,
            constants,
            hash,
            children,
        })
    }
}

/// Decode a complete stripped chunk and detect its binary profile from the header.
/// PS3, Wii U and Xbox 360 have identical headers; this function labels their shared
/// profile Xbox 360 for compatibility. Use [`read_for_target`] to retain a
/// caller-supplied platform identity. PS4, PC64 and PS5 also share a header; `read`
/// labels that profile PS4 for compatibility. Select PC64/PS5 with `read_for_target`.
/// T7 PC and both PS4 hash profiles share the format 14 header; `read` labels it T7 PC.
/// Select T7 PS4 explicitly with `read_for_target` to retain platform identity.
/// The format-14 `TXHASH` type entry defaults to T8 PS4, including PC chunks.
/// The header cannot identify the T7 PS4 hash stride. Use [`Chunk::matching_targets`]
/// to test the logical path or select [`Target::T7Ps4Hash2`] for known stride-two assets.
///
/// # Errors
/// Rejects unsupported headers/debug layouts, invalid metadata, truncated or
/// trailing data, malformed strings, and size/depth/item limit violations.
/// This performs structural checks; use decompiler analysis or checked assembly
/// for instruction operand and control-flow validation.
pub fn read(bytes: &[u8]) -> Result<Chunk> {
    if bytes.len() > MAX_BYTES {
        return Err(Error::new("chunk exceeds 64 MiB limit"));
    }
    let mut r = Reader {
        target: Target::Pc,
        bytes,
        pos: 0,
        items_left: MAX_ITEMS,
    };
    let header = r.take(HEADER.len())?;
    r.target = if header == Target::Pc.header() {
        Target::Pc
    } else if header == Target::Xbox360.header() {
        Target::Xbox360
    } else if header == Target::Ps4.header() {
        Target::Ps4
    } else if header == Target::T7Pc.header() {
        // The additional serialized type identifies T8 despite the shared header.
        Target::T7Pc
    } else {
        return Err(Error::at(0, "unsupported HavokScript header"));
    };
    let n = r.count(9)?;
    r.charge(n)?;
    let mut types = Vec::new();
    for _ in 0..n {
        let id = r.u32()?;
        let name = r
            .string(true)?
            .ok_or_else(|| Error::at(r.pos, "empty type name"))?;
        types.push(TypeEntry { id, name });
    }
    if r.target == Target::T7Pc && types.iter().any(|t| t.id == 13 && t.name == b"TXHASH\0") {
        r.target = Target::T8Ps4;
    }
    let main = r.prototype(0)?;
    if r.pos != bytes.len() {
        return Err(Error::at(r.pos, "unexplained trailing data"));
    }
    Ok(Chunk {
        target: r.target,
        types,
        main,
    })
}

struct Writer<'a> {
    target: Target,
    bytes: Vec<u8>,
    // Counting uses the exact writer traversal without copying payloads.
    position: usize,
    padding_layout: Option<Vec<usize>>,
    items_left: usize,
    auto_padding: &'a std::collections::HashSet<usize>,
    prototypes: usize,
}
impl Writer<'_> {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.items_left = self
            .items_left
            .checked_sub(n)
            .ok_or_else(|| Error::new("serialized item budget exceeded"))?;
        Ok(())
    }
    fn put(&mut self, bytes: &[u8]) -> Result<()> {
        if bytes.len() > MAX_BYTES - self.position {
            return Err(Error::new("chunk exceeds 64 MiB limit"));
        }
        self.position += bytes.len();
        if self.padding_layout.is_none() {
            self.bytes.extend_from_slice(bytes);
        }
        Ok(())
    }
    fn byte(&mut self, x: u8) -> Result<()> {
        self.put(&[x])
    }
    fn u32(&mut self, x: u32) -> Result<()> {
        self.put(&if self.target.is_big_endian() {
            x.to_be_bytes()
        } else {
            x.to_le_bytes()
        })
    }
    fn size(&mut self, n: u64) -> Result<()> {
        if self.target.size_width() == 8 {
            self.put(&if self.target.is_big_endian() {
                n.to_be_bytes()
            } else {
                n.to_le_bytes()
            })
        } else {
            self.u32(u32::try_from(n).map_err(|_| Error::new("size exceeds 32-bit target width"))?)
        }
    }
    fn count(&mut self, n: usize) -> Result<()> {
        if n > i32::MAX as usize {
            return Err(Error::new("count exceeds signed 32-bit range"));
        }
        self.u32(n as u32)
    }
    fn string(&mut self, bytes: Option<&[u8]>, type_name: bool) -> Result<()> {
        if bytes.is_some_and(|bytes| bytes.is_empty()) {
            return Err(Error::new(
                "use None for a null string; non-null strings include a NUL terminator",
            ));
        }
        let bytes = bytes.unwrap_or_default();
        if !bytes.is_empty() && bytes.last() != Some(&0) {
            return Err(Error::new("string lacks NUL terminator"));
        }
        if type_name {
            self.count(bytes.len())?;
        } else {
            self.size(bytes.len() as u64)?;
        }
        self.put(bytes)
    }
    fn prototype(&mut self, p: &Prototype, depth: usize) -> Result<()> {
        let auto_padding =
            self.padding_layout.is_some() || self.auto_padding.contains(&self.prototypes);
        self.prototypes += 1;
        if depth >= MAX_DEPTH {
            return Err(Error::new("prototype nesting limit exceeded"));
        }
        if p.upvalues > 255 || p.parameters > p.max_stack || p.max_stack > 255 {
            return Err(Error::new("invalid prototype register metadata"));
        }
        self.u32(p.upvalues)?;
        self.u32(p.parameters)?;
        self.byte(p.vararg)?;
        self.u32(p.max_stack)?;
        self.size(p.code.len() as u64)?;
        self.charge(p.code.len())?;
        let padding = (4 - self.position % 4) % 4;
        if let Some(layout) = &mut self.padding_layout {
            layout.push(padding);
        }
        if !auto_padding && p.code_padding.len() != padding {
            return Err(Error::new(format!(
                "code padding requires {padding} bytes, got {}; layout changed",
                p.code_padding.len()
            )));
        }
        if auto_padding {
            self.put(&[b'_'; 3][..padding])?;
        } else {
            self.put(&p.code_padding)?;
        }
        for &word in &p.code {
            self.u32(word)?;
        }
        self.count(p.constants.len())?;
        self.charge(p.constants.len())?;
        for k in &p.constants {
            match k {
                Constant::Nil => self.byte(0)?,
                Constant::Boolean(x) => {
                    self.byte(1)?;
                    self.byte(*x)?;
                }
                Constant::LightUserData(x) => {
                    self.byte(2)?;
                    self.size(*x)?;
                }
                Constant::Number(x) => {
                    self.byte(3)?;
                    self.u32(*x)?;
                }
                Constant::String(x) => {
                    self.byte(4)?;
                    self.string(x.as_deref(), false)?;
                }
                Constant::XHash(x) => {
                    if self.target.generation() != crate::bytecode::Generation::T8 {
                        return Err(Error::new("XHash constants require a T8 target"));
                    }
                    self.byte(13)?;
                    self.put(&x.to_le_bytes())?;
                }
                Constant::Ui64(x) => {
                    self.byte(11)?;
                    self.put(&if self.target.is_big_endian() {
                        x.to_be_bytes()
                    } else {
                        x.to_le_bytes()
                    })?;
                }
            }
        }
        match p.hash {
            Some(hash) => {
                self.u32(1)?;
                self.u32(hash)?;
            }
            None => self.u32(0)?,
        }
        self.count(p.children.len())?;
        self.charge(p.children.len())?;
        for child in &p.children {
            self.prototype(child, depth + 1)?;
        }
        Ok(())
    }
}

/// Serialize a chunk using its target profile while preserving raw payloads.
///
/// # Errors
/// Rejects malformed strings/metadata, stale code-padding lengths, values too
/// wide for the target, and size/depth/item limit violations. No automatic
/// padding normalization or instruction semantic validation is performed.
pub fn write(chunk: &Chunk) -> Result<Vec<u8>> {
    write_with_auto_padding(chunk, &Default::default())
}

pub(crate) fn write_with_auto_padding(
    chunk: &Chunk,
    auto_padding: &std::collections::HashSet<usize>,
) -> Result<Vec<u8>> {
    let mut w = Writer {
        target: chunk.target,
        bytes: Vec::new(),
        position: 0,
        padding_layout: None,
        items_left: MAX_ITEMS,
        auto_padding,
        prototypes: 0,
    };
    w.chunk(chunk)?;
    Ok(w.bytes)
}

impl Writer<'_> {
    fn chunk(&mut self, chunk: &Chunk) -> Result<()> {
        self.put(&chunk.target.header())?;
        self.count(chunk.types.len())?;
        self.charge(chunk.types.len())?;
        for t in &chunk.types {
            if t.name.is_empty() {
                return Err(Error::new("empty type name"));
            }
            self.u32(t.id)?;
            self.string(Some(&t.name), true)?;
        }
        self.prototype(&chunk.main, 0)
    }
}

/// Initialize compiler-created padding through the codec's counting writer.
/// Raw write paths still require exact stored padding and never normalize it.
pub(crate) fn initialize_padding(chunk: &mut Chunk) -> Result<()> {
    let auto_padding = Default::default();
    let mut writer = Writer {
        target: chunk.target,
        bytes: Vec::new(),
        position: 0,
        padding_layout: Some(Vec::new()),
        items_left: MAX_ITEMS,
        auto_padding: &auto_padding,
        prototypes: 0,
    };
    writer.chunk(chunk)?;
    fn apply(p: &mut Prototype, padding: &mut impl Iterator<Item = usize>) {
        p.code_padding = vec![b'_'; padding.next().unwrap()];
        for child in &mut p.children {
            apply(child, padding);
        }
    }
    apply(
        &mut chunk.main,
        &mut writer.padding_layout.unwrap().into_iter(),
    );
    Ok(())
}

/// Decode a stripped chunk for an explicitly selected platform.
///
/// Requires the input header to match `target`, then preserves that identity in
/// the returned chunk. PS3, Wii U and Xbox 360 are wire-compatible and cannot be
/// distinguished from their headers. PS4, PC64 and PS5 likewise share a header.
/// T8 PC and PS4 share their header and type table; explicit selection preserves
/// the platform identity, while automatic detection defaults to T8 PS4.
/// Other read errors are the same as [`read`].
pub fn read_for_target(bytes: &[u8], target: Target) -> Result<Chunk> {
    let mut chunk = read(bytes)?;
    if chunk.target.header() != target.header() {
        return Err(Error::at(0, "input header differs from selected target"));
    }
    if (chunk.target.generation() == crate::bytecode::Generation::T8)
        != (target.generation() == crate::bytecode::Generation::T8)
    {
        return Err(Error::at(
            14,
            "serialized type table differs from selected generation",
        ));
    }
    chunk.target = target;
    Ok(chunk)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prototype() -> Prototype {
        Prototype {
            upvalues: 0,
            parameters: 0,
            vararg: 2,
            max_stack: 2,
            code_padding: vec![0xff; 9],
            code: vec![0x12020000],
            constants: vec![
                Constant::Nil,
                Constant::Boolean(2),
                Constant::Number(0x80000000),
                Constant::LightUserData(0x12345678),
                Constant::Ui64(u64::MAX),
                Constant::String(None),
                Constant::String(Some(b"x\0".to_vec())),
            ],
            hash: None,
            children: vec![],
        }
    }

    #[test]
    fn counting_layout_covers_all_payloads_and_absolute_alignment() {
        use clap::ValueEnum;
        for &target in Target::value_variants() {
            for residue in 0..4 {
                let mut main = prototype();
                main.hash = Some(0);
                main.children = vec![prototype(), prototype()];
                main.children[0].constants.push(Constant::String(Some(
                    vec![b'a'; residue].into_iter().chain([0]).collect(),
                )));
                main.children[1].children.push(prototype());
                let mut chunk = Chunk {
                    target,
                    types: vec![TypeEntry {
                        id: 0,
                        name: vec![b't'; residue].into_iter().chain([0]).collect(),
                    }],
                    main,
                };
                if target.generation() == crate::bytecode::Generation::T8 {
                    chunk.types.push(TypeEntry {
                        id: 13,
                        name: b"TXHASH\0".to_vec(),
                    });
                    chunk.main.constants.push(Constant::XHash(u64::MAX));
                }
                assert!(write(&chunk).is_err());
                let expected = write_with_auto_padding(&chunk, &(0..4).collect()).unwrap();
                initialize_padding(&mut chunk).unwrap();
                assert_eq!(write(&chunk).unwrap(), expected);
                assert_eq!(read_for_target(&expected, target).unwrap(), chunk);
                let before = chunk.clone();
                initialize_padding(&mut chunk).unwrap();
                assert_eq!(before, chunk);
            }
        }
    }

    #[test]
    fn counting_layout_checks_limits_before_modifying_padding() {
        let mut chunk = Chunk {
            target: Target::Pc,
            types: vec![],
            main: prototype(),
        };
        chunk.main.constants.push(Constant::LightUserData(u64::MAX));
        let before = chunk.clone();
        assert_eq!(
            initialize_padding(&mut chunk).unwrap_err().message,
            "size exceeds 32-bit target width"
        );
        assert_eq!(chunk, before);
        chunk.main.constants.pop();
        chunk.main.code = vec![0; MAX_ITEMS + 1];
        assert_eq!(
            initialize_padding(&mut chunk).unwrap_err().message,
            "serialized item budget exceeded"
        );
        assert_eq!(chunk.main.code_padding, before.main.code_padding);
    }
}
