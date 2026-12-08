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
    let mut lexer = Lexer::new(source);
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
    fn enter(&mut self) -> Result<()> {
        if self.depth >= 128 {
            return Err(self.error("syntax nesting limit exceeded"));
        }
        self.depth += 1;
        Ok(())
    }
    fn list(&mut self) -> Result<Vec<Expr>> {
        let mut values = vec![self.expr(0)?];
        while self.eat(",")? {
            values.push(self.expr(0)?);
        }
        Ok(values)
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
    fn args(&mut self) -> Result<Vec<Expr>> {
        if self.at("(") && self.token.line != self.previous_end_line {
            return Err(self.error("ambiguous syntax: function call on a new line"));
        }
        if self.eat("(")? {
            let args = if self.at(")") { vec![] } else { self.list()? };
            self.expect(")")?;
            Ok(args)
        } else if self.at("{") {
            self.expect("{")?;
            Ok(vec![self.table_body()?])
        } else if let Kind::String(s) = self.token.kind.clone() {
            self.advance()?;
            Ok(vec![Expr::String(s)])
        } else {
            Err(self.error("expected function arguments"))
        }
    }
    fn table_body(&mut self) -> Result<Expr> {
        let mut fields = Vec::new();
        while !self.at("}") {
            if self.eat("[")? {
                let key = self.expr(0)?;
                self.expect("]")?;
                self.expect("=")?;
                fields.push((Some(key), self.expr(0)?));
                if !self.eat(",")? && !self.eat(";")? {
                    break;
                }
                continue;
            }
            let first = self.expr(0)?;
            let (key, value) = if self.eat("=")? {
                let Expr::Name(name) = first else {
                    return Err(self.error("expected named table field"));
                };
                (Some(Expr::String(name)), self.expr(0)?)
            } else {
                (None, first)
            };
            fields.push((key, value));
            if !self.eat(",")? && !self.eat(";")? {
                break;
            }
        }
        self.expect("}")?;
        Ok(Expr::Table(fields))
    }
    fn expr(&mut self, limit: u8) -> Result<Expr> {
        self.enter()?;
        let result = self.expression(limit);
        self.depth -= 1;
        result
    }
    fn expression(&mut self, limit: u8) -> Result<Expr> {
        let mut value = if self.at("-") || self.at("not") || self.at("#") {
            let op = match self.advance()? {
                Kind::Keyword(s) => s,
                Kind::Symbol(s) => String::from_utf8(s).unwrap(),
                _ => unreachable!(),
            };
            Expr::Unary(op, Box::new(self.expr(8)?))
        } else {
            let kind = self.token.kind.clone();
            match kind {
                Kind::Numeral(n) => {
                    self.advance()?;
                    Expr::Number(literal::parse_for_target(
                        &n,
                        self.integer_literals,
                        self.target,
                    )?)
                }
                Kind::String(s) => {
                    self.advance()?;
                    Expr::String(s)
                }
                Kind::Name(n) => {
                    self.advance()?;
                    Expr::Name(n)
                }
                _ if self.eat("nil")? => Expr::Nil,
                _ if self.eat("true")? => Expr::Bool(true),
                _ if self.eat("false")? => Expr::Bool(false),
                _ if self.eat("...")? => Expr::Vararg,
                _ if self.eat("(")? => {
                    let v = self.expr(0)?;
                    self.expect(")")?;
                    Expr::Group(Box::new(v))
                }
                _ if self.eat("function")? => self.function(false)?,
                _ if self.eat("{")? => self.table_body()?,
                _ => return Err(self.error("expected expression")),
            }
        };
        check_tree_depth(&value)?;
        loop {
            let suffix = self.at(".")
                || self.at("[")
                || self.at(":")
                || self.at("(")
                || self.at("{")
                || matches!(self.token.kind, Kind::String(_));
            if suffix
                && !matches!(
                    value,
                    Expr::Name(_) | Expr::Group(_) | Expr::Index(..) | Expr::Call { .. }
                )
            {
                break;
            }
            if self.eat(".")? {
                value = Expr::Index(Box::new(value), Box::new(Expr::String(self.name()?)));
            } else if self.eat("[")? {
                let k = self.expr(0)?;
                self.expect("]")?;
                value = Expr::Index(Box::new(value), Box::new(k));
            } else if self.eat(":")? {
                let name = self.name()?;
                let args = self.args()?;
                value = Expr::Call {
                    function: Box::new(value),
                    method: Some(name),
                    args,
                };
            } else if self.at("(") || self.at("{") || matches!(self.token.kind, Kind::String(_)) {
                let args = self.args()?;
                value = Expr::Call {
                    function: Box::new(value),
                    method: None,
                    args,
                };
            } else {
                break;
            }
            check_tree_depth(&value)?;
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
                "==" | "~=" | "<" | ">" | "<=" | ">=" => (3, 3),
                ".." => (5, 4),
                "+" | "-" => (6, 6),
                "*" | "/" | "%" => (7, 7),
                "^" => (10, 9),
                _ => break,
            };
            if left <= limit {
                break;
            }
            self.advance()?;
            value = Expr::Binary(op, Box::new(value), Box::new(self.expr(right)?));
            check_tree_depth(&value)?;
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
                name = Expr::Index(Box::new(name), Box::new(Expr::String(self.name()?)));
            }
            let method = self.eat(":")?;
            if method {
                name = Expr::Index(Box::new(name), Box::new(Expr::String(self.name()?)));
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
fn check_tree_depth(expr: &Expr) -> Result<()> {
    fn depth(e: &Expr) -> usize {
        match e {
            Expr::Group(e) | Expr::Unary(_, e) => 1 + depth(e),
            Expr::Binary(_, a, b) | Expr::Index(a, b) => 1 + depth(a).max(depth(b)),
            Expr::Call { function, args, .. } => {
                1 + depth(function).max(args.iter().map(depth).max().unwrap_or(0))
            }
            Expr::Table(fields) => {
                1 + fields
                    .iter()
                    .map(|(k, v)| k.as_ref().map_or(0, depth).max(depth(v)))
                    .max()
                    .unwrap_or(0)
            }
            _ => 1,
        }
    }
    if depth(expr) > 128 {
        Err(Error::new("expression tree depth limit exceeded"))
    } else {
        Ok(())
    }
}
