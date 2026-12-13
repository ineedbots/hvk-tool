//! Byte-oriented Lua 5.1 and T6/T7/T8 tokenization, ported from hksc llex.c.
//! Numeral spellings are retained for the separate target-specific literal parser.
use crate::{Error, Result};

/// Token payload, preserving source bytes for names, numerals and strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Name(Vec<u8>),
    /// T8 hashed identifier, retaining its function-name spelling.
    HashName(Vec<u8>),
    /// T8 quoted hash literal.
    HashString(Vec<u8>),
    Keyword(String),
    Numeral(Vec<u8>),
    String(Vec<u8>),
    Symbol(Vec<u8>),
    Eof,
}
/// A token and its source position; offsets are bytes and lines/columns are one-based.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// Token category and payload.
    pub kind: Kind,
    /// Zero-based source byte offset.
    pub offset: usize,
    /// One-based source line number.
    pub line: usize,
    /// One-based byte column within the source line.
    pub column: usize,
}

/// A bounded byte-oriented lexer borrowing its source buffer.
pub struct Lexer<'a> {
    source: &'a [u8],
    pos: usize,
    line: usize,
    line_start: usize,
    tokens: usize,
    bitwise: bool,
    hashes: bool,
    require_string: bool,
}
impl<'a> Lexer<'a> {
    /// Start lexing, skipping a leading shebang line or UTF-8 BOM when present.
    pub fn new(source: &'a [u8]) -> Self {
        Self::for_target(source, crate::bytecode::Target::Pc)
    }

    /// Enable shifts for T7/T8 and hash literals and require rewriting for T8.
    pub fn for_target(source: &'a [u8], target: crate::bytecode::Target) -> Self {
        let pos = if source.first() == Some(&b'#') {
            source
                .iter()
                .position(|&b| b == b'\n')
                .unwrap_or(source.len())
        } else if source.starts_with(&[0xef, 0xbb, 0xbf]) {
            3
        } else {
            0
        };
        Self {
            source,
            pos,
            line: 1,
            line_start: pos,
            tokens: 0,
            bitwise: target.generation().has_bitwise(),
            hashes: target.generation() == crate::bytecode::Generation::T8,
            require_string: false,
        }
    }
    pub(super) fn line(&self) -> usize {
        self.line
    }
    fn peek(&self) -> Option<u8> {
        self.source.get(self.pos).copied()
    }
    fn error(&self, message: &str) -> Error {
        Error::at(
            self.pos,
            format!(
                "line {}, column {}: {message}",
                self.line,
                self.pos - self.line_start + 1
            ),
        )
    }
    fn newline(&mut self) {
        let old = self.source[self.pos];
        self.pos += 1;
        if self
            .peek()
            .is_some_and(|b| matches!(b, b'\r' | b'\n') && b != old)
        {
            self.pos += 1;
        }
        self.line += 1;
        self.line_start = self.pos;
    }
    fn delimiter(&self, at: usize, bracket: u8) -> Option<usize> {
        if self.source.get(at) != Some(&bracket) {
            return None;
        }
        let mut end = at + 1;
        while self.source.get(end) == Some(&b'=') {
            end += 1;
        }
        (self.source.get(end) == Some(&bracket)).then_some(end - at - 1)
    }
    fn long_string(&mut self, level: usize) -> Result<Vec<u8>> {
        self.pos += level + 2;
        if matches!(self.peek(), Some(b'\r' | b'\n')) {
            self.newline();
        }
        let mut value = Vec::new();
        loop {
            match self.peek() {
                None => return Err(self.error("unfinished long string or comment")),
                Some(b']') if self.delimiter(self.pos, b']') == Some(level) => {
                    self.pos += level + 2;
                    return Ok(value);
                }
                Some(b'\r' | b'\n') => {
                    self.newline();
                    value.push(b'\n');
                }
                Some(b) => {
                    value.push(b);
                    self.pos += 1;
                }
            }
        }
    }
    fn quoted(&mut self, quote: u8) -> Result<Vec<u8>> {
        self.pos += 1;
        let mut value = Vec::new();
        loop {
            match self.peek() {
                None | Some(b'\r' | b'\n') => return Err(self.error("unfinished string")),
                Some(b) if b == quote => {
                    self.pos += 1;
                    return Ok(value);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    let b = self.peek().ok_or_else(|| self.error("unfinished escape"))?;
                    if matches!(b, b'\r' | b'\n') {
                        self.newline();
                        value.push(b'\n');
                        continue;
                    }
                    if b.is_ascii_digit() {
                        let mut n = 0u16;
                        for _ in 0..3 {
                            let Some(b) = self.peek().filter(u8::is_ascii_digit) else {
                                break;
                            };
                            n = n * 10 + u16::from(b - b'0');
                            self.pos += 1;
                        }
                        if n > 255 {
                            return Err(self.error("escape sequence too large"));
                        }
                        value.push(n as u8);
                    } else {
                        value.push(match b {
                            b'a' => 7,
                            b'b' => 8,
                            b'f' => 12,
                            b'n' => 10,
                            b'r' => 13,
                            b't' => 9,
                            b'v' => 11,
                            _ => b,
                        });
                        self.pos += 1;
                    }
                }
                Some(b) => {
                    value.push(b);
                    self.pos += 1;
                }
            }
        }
    }
    /// Read the next token, decoding Lua string escapes while retaining numeral text.
    /// Returns EOF repeatedly at end of input; malformed tokens, unterminated
    /// strings/comments and token-limit violations return errors.
    pub fn next_token(&mut self) -> Result<Token> {
        self.tokens += 1;
        if self.tokens > crate::bytecode::MAX_ITEMS {
            return Err(self.error("source token budget exceeded"));
        }
        loop {
            match self.peek() {
                Some(b'\r' | b'\n') => self.newline(),
                Some(b' ' | b'\t' | 0x0b | 0x0c) => self.pos += 1,
                Some(b'-') if self.source.get(self.pos + 1) == Some(&b'-') => {
                    self.pos += 2;
                    if let Some(level) = self.delimiter(self.pos, b'[') {
                        self.long_string(level)?;
                    } else {
                        while self.peek().is_some_and(|b| !matches!(b, b'\r' | b'\n')) {
                            self.pos += 1;
                        }
                    }
                }
                _ => break,
            }
        }
        let offset = self.pos;
        let line = self.line;
        let column = self.pos - self.line_start + 1;
        let quoted = matches!(self.peek(), Some(b'\'' | b'"'));
        let mut kind = match self.peek() {
            None => Kind::Eof,
            Some(b'@') if self.hashes => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'\'' | b'"')) {
                    Kind::HashString(self.quoted(self.source[self.pos])?)
                } else {
                    let start = self.pos;
                    if !self
                        .peek()
                        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
                    {
                        return Err(self.error("expected identifier or quoted string after @"));
                    }
                    while self
                        .peek()
                        .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                    {
                        self.pos += 1;
                    }
                    Kind::HashName(self.source[start..self.pos].to_vec())
                }
            }
            Some(b'\'' | b'"') => Kind::String(self.quoted(self.source[self.pos])?),
            Some(b'[') if self.delimiter(self.pos, b'[').is_some() => {
                Kind::String(self.long_string(self.delimiter(self.pos, b'[').unwrap())?)
            }
            Some(b) if b.is_ascii_alphabetic() || b == b'_' => {
                self.pos += 1;
                while self
                    .peek()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    self.pos += 1;
                }
                let name = &self.source[offset..self.pos];
                const WORDS: &[&[u8]] = &[
                    b"and",
                    b"break",
                    b"do",
                    b"else",
                    b"elseif",
                    b"end",
                    b"false",
                    b"for",
                    b"function",
                    b"if",
                    b"in",
                    b"local",
                    b"nil",
                    b"not",
                    b"or",
                    b"repeat",
                    b"return",
                    b"then",
                    b"true",
                    b"until",
                    b"while",
                    b"hstructure",
                    b"hmake",
                ];
                if WORDS.contains(&name) {
                    Kind::Keyword(String::from_utf8(name.to_vec()).unwrap())
                } else {
                    Kind::Name(name.to_vec())
                }
            }
            Some(b)
                if b.is_ascii_digit()
                    || (b == b'.'
                        && self
                            .source
                            .get(self.pos + 1)
                            .is_some_and(u8::is_ascii_digit)) =>
            {
                while self.peek().is_some_and(|b| b.is_ascii_digit() || b == b'.') {
                    self.pos += 1;
                }
                if matches!(self.peek(), Some(b'e' | b'E')) {
                    self.pos += 1;
                    if matches!(self.peek(), Some(b'+' | b'-')) {
                        self.pos += 1;
                    }
                }
                while self
                    .peek()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    self.pos += 1;
                }
                Kind::Numeral(self.source[offset..self.pos].to_vec())
            }
            Some(_) => {
                let rest = &self.source[self.pos..];
                let n = if rest.starts_with(b"...") {
                    3
                } else if (self.bitwise && (rest.starts_with(b"<<") || rest.starts_with(b">>")))
                    || [b"..", b"==", b"~=", b"<=", b">="]
                        .iter()
                        .any(|s| rest.starts_with(*s))
                {
                    2
                } else {
                    1
                };
                self.pos += n;
                Kind::Symbol(self.source[offset..self.pos].to_vec())
            }
        };
        // The shipping T8 lexer rewrites a quoted string immediately after
        // the ordinary `require` name. Parenthesized calls and long strings
        // have intervening tokens and retain their literal string payload.
        if self.hashes
            && self.require_string
            && quoted
            && let Kind::String(value) = &mut kind
        {
            if value.len() > 255 {
                return Err(self.error("T8 require string exceeds 255 bytes"));
            }
            let path: Vec<_> = value
                .iter()
                .map(|&b| if b == b'.' { b'/' } else { b })
                .collect();
            *value = format!("x64:{:x}", crate::hash::xhash(&path)).into_bytes();
        }
        self.require_string = matches!(&kind,Kind::Name(name) if name==b"require");
        Ok(Token {
            kind,
            offset,
            line,
            column,
        })
    }
}
