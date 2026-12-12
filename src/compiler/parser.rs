//! Syntax tree preserving expression grouping and source order for codegen.
use super::{
    lexer::{Kind, Lexer, Token},
    literal,
};
use crate::{Error, Result, bytecode::Constant};

/// Statements in source order within one lexical block.
pub type Block = Vec<Statement>;
/// Parsed Lua expression preserving grouping and numeral payloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Nil,
    Bool(bool),
    Number(Constant),
    String(Vec<u8>),
    /// T8 field name retaining the @ marker for function identity construction.
    HashName(Vec<u8>),
    Name(Vec<u8>),
    Vararg,
    Group(Box<Expr>),
    Unary(String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Call {
        function: Box<Expr>,
        method: Option<Vec<u8>>,
        args: Vec<Expr>,
    },
    Table(Vec<(Option<Expr>, Expr)>),
    Function {
        params: Vec<Vec<u8>>,
        vararg: bool,
        body: Block,
    },
}
/// Parsed statement, before binding analysis and register allocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Statement {
    Local(Vec<Vec<u8>>, Vec<Expr>),
    LocalFunction(Vec<u8>, Expr),
    Assign(Vec<Expr>, Vec<Expr>),
    Call(Expr),
    Return(Vec<Expr>),
    Break,
    Do(Block),
    While(Expr, Block),
    Repeat(Block, Expr),
    If(Vec<(Expr, Block)>, Option<Block>),
    NumericFor(Vec<u8>, Expr, Expr, Option<Expr>, Block),
    GenericFor(Vec<Vec<u8>>, Vec<Expr>, Block),
    Function(Expr, Expr, bool),
}

/// Parse Lua using PC integer literal widths. Does not perform binding analysis.
/// See [`parse_for_target`] for platform selection and failures.
pub fn parse(source: &[u8], integer_literals: bool) -> Result<Block> {
    parse_for_target(source, integer_literals, crate::bytecode::Target::Pc)
}
/// Parse a bounded source buffer using the target integer literal width.
/// Rejects lexical/syntax errors and size, token or nesting limit violations.
/// The AST retains explicit parentheses and source order for exact code generation.
pub fn parse_for_target(
    source: &[u8],
    integer_literals: bool,
    target: crate::bytecode::Target,
) -> Result<Block> {
    crate::stack::run(|| parse_inner(source, integer_literals, target))
}

fn parse_inner(
    source: &[u8],
    integer_literals: bool,
    target: crate::bytecode::Target,
) -> Result<Block> {
    if source.len() > crate::bytecode::MAX_BYTES {
        return Err(Error::new("source size limit exceeded"));
    }
    let mut lexer = Lexer::for_target(source, target);
    let token = lexer.next_token()?;
    let mut p = Parser {
        lexer,
        token,
        integer_literals,
        target,
        depth: 0,
        previous_end_line: 1,
    };
    let block = p.block(&[])?;
    if p.token.kind != Kind::Eof {
        return Err(p.error("unexpected token"));
    }
    Ok(block)
}
struct Parser<'a> {
    lexer: Lexer<'a>,
    token: Token,
    integer_literals: bool,
    target: crate::bytecode::Target,
    depth: usize,
    previous_end_line: usize,
}
impl Parser<'_> {
    fn error(&self, msg: &str) -> Error {
        Error::at(
            self.token.offset,
            format!(
                "line {}, column {}: {msg}",
                self.token.line, self.token.column
            ),
        )
    }
    fn at(&self, s: &str) -> bool {
        match &self.token.kind {
            Kind::Keyword(k) => k == s,
            Kind::Symbol(k) => k == s.as_bytes(),
            _ => false,
        }
    }
    fn advance(&mut self) -> Result<Kind> {
        self.previous_end_line = self.lexer.line();
        let next = self.lexer.next_token()?;
        Ok(std::mem::replace(&mut self.token, next).kind)
    }
    fn eat(&mut self, s: &str) -> Result<bool> {
        if self.at(s) {
            self.advance()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
    fn expect(&mut self, s: &str) -> Result<()> {
        if self.eat(s)? {
            Ok(())
        } else {
            Err(self.error(&format!("expected {s}")))
        }
    }
    fn name(&mut self) -> Result<Vec<u8>> {
        if !matches!(self.token.kind, Kind::Name(_)) {
            return Err(self.error("expected name"));
        }
        match self.advance()? {
            Kind::Name(n) => Ok(n),
            _ => unreachable!(),
        }
    }
    fn field_key(&mut self) -> Result<Expr> {
        if let Kind::HashName(name) = self.token.kind.clone() {
            self.advance()?;
            Ok(Expr::HashName(name))
        } else {
            Ok(Expr::String(self.name()?))
        }
    }
    fn method_name(&mut self) -> Result<Vec<u8>> {
        match self.field_key()? {
            Expr::HashName(n) => Ok([b"@".as_slice(), &n].concat()),
            Expr::String(n) => Ok(n),
            _ => unreachable!(),
        }
    }
    fn enter(&mut self) -> Result<()> {
        if self.depth >= 128 {
            return Err(self.error("syntax nesting limit exceeded"));
        }
        self.depth += 1;
        Ok(())
    }
    fn list(&mut self) -> Result<Vec<Expr>> {
        self.tracked_list().map(|(values, _)| values)
    }
    fn tracked_list(&mut self) -> Result<(Vec<Expr>, usize)> {
        let first = self.tracked_expr(0)?;
        let mut depth = first.depth;
        let mut values = vec![first.value];
        while self.eat(",")? {
            let value = self.tracked_expr(0)?;
            depth = depth.max(value.depth);
            values.push(value.value);
        }
        Ok((values, depth))
    }
    fn function(&mut self, method: bool) -> Result<Expr> {
        self.expect("(")?;
        let mut params = Vec::new();
        if method {
            params.push(b"self".to_vec());
        }
        let mut vararg = false;
        if !self.at(")") {
            loop {
                if self.eat("...")? {
                    vararg = true;
                    break;
                }
                params.push(self.name()?);
                if !self.eat(",")? {
                    break;
                }
            }
        }
        self.expect(")")?;
        let body = self.block(&["end"])?;
        self.expect("end")?;
        Ok(Expr::Function {
            params,
            vararg,
            body,
        })
    }
    fn args(&mut self) -> Result<(Vec<Expr>, usize)> {
        if self.at("(") && self.token.line != self.previous_end_line {
            return Err(self.error("ambiguous syntax: function call on a new line"));
        }
        if self.eat("(")? {
            let args = if self.at(")") {
                (vec![], 0)
            } else {
                self.tracked_list()?
            };
            self.expect(")")?;
            Ok(args)
        } else if self.at("{") {
            self.expect("{")?;
            let table = self.table_body()?;
            Ok((vec![table.value], table.depth))
        } else if let Kind::String(s) = self.token.kind.clone() {
            self.advance()?;
            Ok((vec![Expr::String(s)], 1))
        } else {
            Err(self.error("expected function arguments"))
        }
    }
    fn table_body(&mut self) -> Result<ParsedExpr> {
        let mut fields = Vec::new();
        let mut depth = 0;
        while !self.at("}") {
            if self.eat("[")? {
                let key = self.tracked_expr(0)?;
                self.expect("]")?;
                self.expect("=")?;
                let value = self.tracked_expr(0)?;
                depth = depth.max(key.depth).max(value.depth);
                fields.push((Some(key.value), value.value));
                if !self.eat(",")? && !self.eat(";")? {
                    break;
                }
                continue;
            }
            let first = self.tracked_expr(0)?;
            let (key, value) = if self.eat("=")? {
                let Expr::Name(name) = first.value else {
                    return Err(self.error("expected named table field"));
                };
                let value = self.tracked_expr(0)?;
                depth = depth.max(1).max(value.depth);
                (Some(Expr::String(name)), value.value)
            } else {
                depth = depth.max(first.depth);
                (None, first.value)
            };
            fields.push((key, value));
            if !self.eat(",")? && !self.eat(";")? {
                break;
            }
        }
        self.expect("}")?;
        Ok(ParsedExpr {
            value: Expr::Table(fields),
            depth: depth + 1,
        })
    }
    fn expr(&mut self, limit: u8) -> Result<Expr> {
        self.tracked_expr(limit).map(|parsed| parsed.value)
    }
    fn tracked_expr(&mut self, limit: u8) -> Result<ParsedExpr> {
        self.enter()?;
        let result = self.expression(limit);
        self.depth -= 1;
        result
    }
    fn expression(&mut self, limit: u8) -> Result<ParsedExpr> {
        let mut value = if self.at("-") || self.at("not") || self.at("#") {
            let op = match self.advance()? {
                Kind::Keyword(s) => s,
                Kind::Symbol(s) => String::from_utf8(s).unwrap(),
                _ => unreachable!(),
            };
            let child = self.tracked_expr(8)?;
            ParsedExpr {
                depth: child.depth + 1,
                value: Expr::Unary(op, Box::new(child.value)),
            }
        } else {
            let kind = self.token.kind.clone();
            match kind {
                Kind::HashString(s) | Kind::HashName(s) => {
                    self.advance()?;
                    ParsedExpr::leaf(Expr::Number(Constant::XHash(crate::hash::xhash(&s))))
                }
                Kind::Numeral(n) => {
                    self.advance()?;
                    ParsedExpr::leaf(Expr::Number(literal::parse_for_target(
                        &n,
                        self.integer_literals,
                        self.target,
                    )?))
                }
                Kind::String(s) => {
                    self.advance()?;
                    ParsedExpr::leaf(Expr::String(s))
                }
                Kind::Name(n) => {
                    self.advance()?;
                    ParsedExpr::leaf(Expr::Name(n))
                }
                _ if self.eat("nil")? => ParsedExpr::leaf(Expr::Nil),
                _ if self.eat("true")? => ParsedExpr::leaf(Expr::Bool(true)),
                _ if self.eat("false")? => ParsedExpr::leaf(Expr::Bool(false)),
                _ if self.eat("...")? => ParsedExpr::leaf(Expr::Vararg),
                _ if self.eat("(")? => {
                    let child = self.tracked_expr(0)?;
                    self.expect(")")?;
                    ParsedExpr {
                        depth: child.depth + 1,
                        value: Expr::Group(Box::new(child.value)),
                    }
                }
                _ if self.eat("function")? => ParsedExpr::leaf(self.function(false)?),
                _ if self.eat("{")? => self.table_body()?,
                _ => return Err(self.error("expected expression")),
            }
        };
        value.check_depth()?;
        loop {
            let suffix = self.at(".")
                || self.at("[")
                || self.at(":")
                || self.at("(")
                || self.at("{")
                || matches!(self.token.kind, Kind::String(_));
            if suffix
                && !matches!(
                    value.value,
                    Expr::Name(_) | Expr::Group(_) | Expr::Index(..) | Expr::Call { .. }
                )
            {
                break;
            }
            if self.eat(".")? {
                value = ParsedExpr {
                    depth: value.depth + 1,
                    value: Expr::Index(Box::new(value.value), Box::new(self.field_key()?)),
                };
            } else if self.eat("[")? {
                let key = self.tracked_expr(0)?;
                self.expect("]")?;
                value = ParsedExpr {
                    depth: 1 + value.depth.max(key.depth),
                    value: Expr::Index(Box::new(value.value), Box::new(key.value)),
                };
            } else if self.eat(":")? {
                let name = self.method_name()?;
                let (args, depth) = self.args()?;
                value = ParsedExpr {
                    depth: 1 + value.depth.max(depth),
                    value: Expr::Call {
                        function: Box::new(value.value),
                        method: Some(name),
                        args,
                    },
                };
            } else if self.at("(") || self.at("{") || matches!(self.token.kind, Kind::String(_)) {
                let (args, depth) = self.args()?;
                value = ParsedExpr {
                    depth: 1 + value.depth.max(depth),
                    value: Expr::Call {
                        function: Box::new(value.value),
                        method: None,
                        args,
                    },
                };
            } else {
                break;
            }
            value.check_depth()?;
        }
        loop {
            let op = match &self.token.kind {
                Kind::Keyword(s) => s.clone(),
                Kind::Symbol(s) => String::from_utf8_lossy(s).into_owned(),
                _ => break,
            };
            let (left, right) = match op.as_str() {
                "or" => (1, 1),
                "and" => (2, 2),
                "==" | "~=" | "<=" | ">=" | "<" | ">" => (3, 3),
                ".." => (5, 4),
                "<<" | ">>" if self.target.generation().has_bitwise() => (5, 5),
                "&" | "|" if self.target.generation().has_bitwise() => (4, 4),
                "+" | "-" => (6, 6),
                "*" | "/" | "%" => (7, 7),
                "^" => (10, 9),
                _ => break,
            };
            if left <= limit {
                break;
            }
            self.advance()?;
            let child = self.tracked_expr(right)?;
            value = ParsedExpr {
                depth: 1 + value.depth.max(child.depth),
                value: Expr::Binary(op, Box::new(value.value), Box::new(child.value)),
            };
            value.check_depth()?;
        }
        Ok(value)
    }
    fn block(&mut self, ends: &[&str]) -> Result<Block> {
        self.enter()?;
        let result = (|| {
            let mut body = Vec::new();
            while self.token.kind != Kind::Eof && !ends.iter().any(|s| self.at(s)) {
                if self.eat(";")? {
                    continue;
                }
                let stmt = self.statement()?;
                let last = matches!(stmt, Statement::Return(_) | Statement::Break);
                body.push(stmt);
                self.eat(";")?;
                if last {
                    break;
                }
            }
            Ok(body)
        })();
        self.depth -= 1;
        result
    }
    fn statement(&mut self) -> Result<Statement> {
        if self.eat("local")? {
            if self.eat("function")? {
                let n = self.name()?;
                return Ok(Statement::LocalFunction(n, self.function(false)?));
            }
            let mut names = vec![self.name()?];
            while self.eat(",")? {
                names.push(self.name()?);
            }
            let values = if self.eat("=")? { self.list()? } else { vec![] };
            return Ok(Statement::Local(names, values));
        }
        if self.eat("return")? {
            let empty = matches!(self.token.kind, Kind::Eof)
                || [";", "end", "else", "elseif", "until"]
                    .iter()
                    .any(|s| self.at(s));
            return Ok(Statement::Return(if empty { vec![] } else { self.list()? }));
        }
        if self.eat("break")? {
            return Ok(Statement::Break);
        }
        if self.eat("do")? {
            let b = self.block(&["end"])?;
            self.expect("end")?;
            return Ok(Statement::Do(b));
        }
        if self.eat("while")? {
            let e = self.expr(0)?;
            self.expect("do")?;
            let b = self.block(&["end"])?;
            self.expect("end")?;
            return Ok(Statement::While(e, b));
        }
        if self.eat("repeat")? {
            let b = self.block(&["until"])?;
            self.expect("until")?;
            return Ok(Statement::Repeat(b, self.expr(0)?));
        }
        if self.eat("if")? {
            let mut branches = Vec::new();
            loop {
                let e = self.expr(0)?;
                self.expect("then")?;
                branches.push((e, self.block(&["else", "elseif", "end"])?));
                if !self.eat("elseif")? {
                    break;
                }
            }
            let otherwise = if self.eat("else")? {
                Some(self.block(&["end"])?)
            } else {
                None
            };
            self.expect("end")?;
            return Ok(Statement::If(branches, otherwise));
        }
        if self.eat("for")? {
            let name = self.name()?;
            if self.eat("=")? {
                let start = self.expr(0)?;
                self.expect(",")?;
                let end = self.expr(0)?;
                let step = if self.eat(",")? {
                    Some(self.expr(0)?)
                } else {
                    None
                };
                self.expect("do")?;
                let b = self.block(&["end"])?;
                self.expect("end")?;
                return Ok(Statement::NumericFor(name, start, end, step, b));
            }
            let mut names = vec![name];
            while self.eat(",")? {
                names.push(self.name()?);
            }
            self.expect("in")?;
            let values = self.list()?;
            self.expect("do")?;
            let b = self.block(&["end"])?;
            self.expect("end")?;
            return Ok(Statement::GenericFor(names, values, b));
        }
        if self.eat("function")? {
            let mut name = Expr::Name(self.name()?);
            while self.eat(".")? {
                name = Expr::Index(Box::new(name), Box::new(self.field_key()?));
            }
            let method = self.eat(":")?;
            if method {
                name = Expr::Index(Box::new(name), Box::new(self.field_key()?));
            }
            return Ok(Statement::Function(name, self.function(method)?, method));
        }
        let first = self.expr(100)?;
        if matches!(first, Expr::Call { .. }) && !self.at(",") && !self.at("=") {
            return Ok(Statement::Call(first));
        }
        let mut vars = vec![first];
        while self.eat(",")? {
            vars.push(self.expr(100)?);
        }
        if vars
            .iter()
            .any(|v| !matches!(v, Expr::Name(_) | Expr::Index(..)))
        {
            return Err(self.error("invalid assignment target"));
        }
        self.expect("=")?;
        Ok(Statement::Assign(vars, self.list()?))
    }
}
// Private parsing metadata: public ASTs remain unchanged, and function bodies
// retain their own checks rather than contributing to the enclosing expression.
struct ParsedExpr {
    value: Expr,
    depth: usize,
}
impl ParsedExpr {
    fn leaf(value: Expr) -> Self {
        Self { value, depth: 1 }
    }
    fn check_depth(&self) -> Result<()> {
        if self.depth > 128 {
            Err(Error::new("expression tree depth limit exceeded"))
        } else {
            Ok(())
        }
    }
}
