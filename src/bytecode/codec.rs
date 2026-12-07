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
        Ok(match self.target {
            Target::Pc | Target::Ps4 | Target::Pc64 | Target::Ps5 => u32::from_le_bytes(bytes),
            Target::Xbox360 | Target::Ps3 | Target::WiiU => u32::from_be_bytes(bytes),
        })
    }
    fn size(&mut self) -> Result<u64> {
        if self.target.size_width() == 8 {
            Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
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
                    Constant::Ui64(match self.target {
                        Target::Pc | Target::Ps4 | Target::Pc64 | Target::Ps5 => {
                            u64::from_le_bytes(bytes)
                        }
                        Target::Xbox360 | Target::Ps3 | Target::WiiU => u64::from_be_bytes(bytes),
                    })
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
                    format!("unsupported debug layout {marker}; only stripped T6 chunks supported"),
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
    } else {
        return Err(Error::at(0, "unsupported T6 header"));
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

struct Writer {
    target: Target,
    bytes: Vec<u8>,
    items_left: usize,
    auto_padding: std::collections::HashSet<usize>,
    prototypes: usize,
}
impl Writer {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.items_left = self
            .items_left
            .checked_sub(n)
            .ok_or_else(|| Error::new("serialized item budget exceeded"))?;
        Ok(())
    }
    fn put(&mut self, bytes: &[u8]) -> Result<()> {
        if bytes.len() > MAX_BYTES - self.bytes.len() {
            return Err(Error::new("chunk exceeds 64 MiB limit"));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(())
    }
    fn byte(&mut self, x: u8) -> Result<()> {
        self.put(&[x])
    }
    fn u32(&mut self, x: u32) -> Result<()> {
        self.put(&match self.target {
            Target::Pc | Target::Ps4 | Target::Pc64 | Target::Ps5 => x.to_le_bytes(),
            Target::Xbox360 | Target::Ps3 | Target::WiiU => x.to_be_bytes(),
        })
    }
    fn size(&mut self, n: u64) -> Result<()> {
        if self.target.size_width() == 8 {
            self.put(&n.to_le_bytes())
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
        let auto_padding = self.auto_padding.contains(&self.prototypes);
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
        let padding = (4 - self.bytes.len() % 4) % 4;
        if !auto_padding && p.code_padding.len() != padding {
            return Err(Error::new(format!(
                "code padding requires {padding} bytes, got {}; layout changed",
                p.code_padding.len()
            )));
        }
        if auto_padding {
            self.put(&vec![b'_'; padding])?;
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
                Constant::Ui64(x) => {
                    self.byte(11)?;
                    self.put(&match self.target {
                        Target::Pc | Target::Ps4 | Target::Pc64 | Target::Ps5 => x.to_le_bytes(),
                        Target::Xbox360 | Target::Ps3 | Target::WiiU => x.to_be_bytes(),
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
        items_left: MAX_ITEMS,
        auto_padding: auto_padding.clone(),
        prototypes: 0,
    };
    w.put(&chunk.target.header())?;
    w.count(chunk.types.len())?;
    w.charge(chunk.types.len())?;
    for t in &chunk.types {
        if t.name.is_empty() {
            return Err(Error::new("empty type name"));
        }
        w.u32(t.id)?;
        w.string(Some(&t.name), true)?;
    }
    w.prototype(&chunk.main, 0)?;
    Ok(w.bytes)
}

/// Decode a stripped chunk for an explicitly selected platform.
///
/// Requires the input header to match `target`, then preserves that identity in
/// the returned chunk. PS3, Wii U and Xbox 360 are wire-compatible and cannot be
/// distinguished from their headers. PS4, PC64 and PS5 likewise share a header.
/// Other read errors are the same as [`read`].
pub fn read_for_target(bytes: &[u8], target: Target) -> Result<Chunk> {
    let mut chunk = read(bytes)?;
    if chunk.target.header() != target.header() {
        return Err(Error::at(0, "input header differs from selected target"));
    }
    chunk.target = target;
    Ok(chunk)
}
