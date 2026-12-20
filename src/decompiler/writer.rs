//! Lua 5.1 precedence and multi-value aware source writer, ported from LuaWriter.cs.
use super::ast::*;
use crate::{
    Error, Result,
    bytecode::{MAX_BYTES, MAX_DEPTH, MAX_ITEMS},
};

/// Check whether bytes form a non-keyword ASCII Lua identifier.
pub fn is_identifier(bytes: &[u8]) -> bool {
    is_hash_identifier(bytes)
        && !matches!(
            bytes,
            b"and"
                | b"break"
                | b"do"
                | b"else"
                | b"elseif"
                | b"end"
                | b"false"
                | b"for"
                | b"function"
                | b"hmake"
                | b"hstructure"
                | b"if"
                | b"in"
                | b"local"
                | b"nil"
                | b"not"
                | b"or"
                | b"repeat"
                | b"return"
                | b"then"
                | b"true"
                | b"until"
                | b"while"
        )
}

/// T8 @ identifiers use the same byte grammar but may name reserved words.
pub(crate) fn is_hash_identifier(bytes: &[u8]) -> bool {
    bytes
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || *b == b'_')
}

fn append(out: &mut String, text: &str) -> Result<()> {
    if text.len() > MAX_BYTES.saturating_sub(out.len()) {
        return Err(Error::new("decompiled source exceeds size limit"));
    }
    out.push_str(text);
    Ok(())
}

/// Quote arbitrary bytes as a Lua string, using escapes to preserve every byte.
/// The input has no implicit NUL terminator. Returns an error if escaped output
/// exceeds the source size limit.
pub fn string(bytes: &[u8]) -> Result<String> {
    let mut out = String::from("\"");
    for &b in bytes {
        let escaped = match b {
            b'"' => "\\\"".into(),
            b'\\' => "\\\\".into(),
            b'\n' => "\\n".into(),
            b'\r' => "\\r".into(),
            b'\t' => "\\t".into(),
            32..=126 => char::from(b).to_string(),
            // Decimal escapes preserve byte strings even when the source is UTF-8.
            _ => format!("\\{b:03}"),
        };
        append(&mut out, &escaped)?;
    }
    append(&mut out, "\"")?;
    Ok(out)
}

/// Render float32 bits as Lua source that reparses to the same float32 value.
/// Preserves signed zero and emits overflowing exponents for infinities.
/// NaN payloads have no exact supported literal and return an error.
pub fn number(bits: u32) -> Result<String> {
    let value = f32::from_bits(bits);
    if value.is_nan() {
        return Err(Error::new("NaN constant has no exact Lua literal"));
    }
    if value == f32::INFINITY {
        return Ok("1e999".into());
    }
    if value == f32::NEG_INFINITY {
        return Ok("-1e999".into());
    }
    if value == 0.0 {
        return Ok(if value.is_sign_negative() { "-0" } else { "0" }.into());
    }
    let shortest = value.to_string();
    if shortest
        .parse::<f64>()
        .is_ok_and(|v| (v as f32).to_bits() == bits)
    {
        return Ok(shortest);
    }
    Ok(f64::from(value).to_string())
}

/// Render a well-formed recovered AST with precedence and multivalue semantics.
/// Variable IDs must refer to the program variable table. Rejects invalid local
/// names and source size/nesting/work limits. This writer alone does not prove
/// bytecode equivalence; use [`super::decompile`] for verified recovery.
pub fn write(program: &Program) -> Result<String> {
    write_mapped(program, &super::XHashNames::default(), false)
}

pub(super) fn write_mapped(
    program: &Program,
    mappings: &super::XHashNames,
    require_paths: bool,
) -> Result<String> {
    for v in &program.variables {
        if !is_identifier(v.name.as_bytes()) {
            return Err(Error::new(format!("invalid Lua local name {}", v.name)));
        }
    }
    let mut writer = Writer {
        mappings,
        require_paths,
        program,
        output: String::new(),
        indent: 0,
        depth: 0,
        work: MAX_ITEMS,
    };
    writer.block(&program.main.body)?;
    Ok(writer.output)
}

struct Writer<'a> {
    mappings: &'a super::XHashNames,
    require_paths: bool,
    program: &'a Program,
    output: String,
    indent: usize,
    depth: usize,
    work: usize,
}
impl Writer<'_> {
    fn charge(&mut self) -> Result<()> {
        self.work = self
            .work
            .checked_sub(1)
            .ok_or_else(|| Error::new("Lua writer node budget exceeded"))?;
        if self.depth >= MAX_DEPTH {
            return Err(Error::new("Lua writer nesting limit exceeded"));
        }
        Ok(())
    }
    fn variable(&self, id: VariableId) -> Result<String> {
        self.program
            .variables
            .get(id)
            .map(|v| v.name.clone())
            .ok_or_else(|| Error::new(format!("unknown local identity {id}")))
    }
    fn names(&self, ids: &[VariableId]) -> Result<String> {
        Ok(ids
            .iter()
            .map(|&id| self.variable(id))
            .collect::<Result<Vec<_>>>()?
            .join(", "))
    }
    fn line(&mut self, text: &str) -> Result<()> {
        append(&mut self.output, &"\t".repeat(self.indent))?;
        append(&mut self.output, text)?;
        append(&mut self.output, "\n")
    }
    fn block(&mut self, body: &Block) -> Result<()> {
        self.charge()?;
        self.depth += 1;
        let last_effective = body
            .iter()
            .rposition(|s| !matches!(s, Statement::Comment(_)));
        for (index, stmt) in body.iter().enumerate() {
            let last = last_effective.is_none_or(|last| index >= last);
            self.statement(stmt, last)?;
        }
        self.depth -= 1;
        Ok(())
    }
    fn nested(&mut self, body: &Block) -> Result<()> {
        self.indent += 1;
        self.block(body)?;
        self.indent -= 1;
        Ok(())
    }
    fn statement(&mut self, s: &Statement, last: bool) -> Result<()> {
        use Statement::*;
        self.charge()?;
        match s {
            Local { variables, values } => {
                let mut line = format!("local {}", self.names(variables)?);
                if !values.is_empty() {
                    append(&mut line, &format!(" = {}", self.list(values)?))?;
                }
                self.line(&format!("{line};"))
            }
            Assign { targets, values } => {
                for target in targets {
                    if !matches!(
                        target,
                        Expr::Global(_) | Expr::Local(_) | Expr::Upvalue(_) | Expr::Index(..)
                    ) {
                        return Err(Error::new("invalid Lua assignment target"));
                    }
                }
                let line = format!("{} = {}", self.list(targets)?, self.list(values)?);
                self.line(&format!("{line};"))
            }
            Call(call) => {
                if !matches!(call, Expr::Call { .. }) {
                    return Err(Error::new("call statement requires a call"));
                }
                let text = self.expr(call)?;
                self.line(&format!("{text};"))
            }
            Return(values) => {
                let mut line = "return".to_owned();
                if !values.is_empty() {
                    append(&mut line, &format!(" {}", self.list(values)?))?;
                }
                if !last {
                    line = format!("do {line} end");
                }
                self.line(&line)
            }
            Break => self.line(if last { "break" } else { "do break end" }),
            Do(body) => {
                self.line("do")?;
                self.nested(body)?;
                self.line("end")
            }
            If {
                condition,
                then_body,
                else_body,
            } => {
                let expr = self.expr(condition)?;
                self.line(&format!("if {expr} then"))?;
                self.nested(then_body)?;
                let mut other = else_body.as_ref();
                while let Some(body) = other {
                    if let [
                        If {
                            condition,
                            then_body,
                            else_body,
                        },
                    ] = body.as_slice()
                    {
                        let expr = self.expr(condition)?;
                        self.line(&format!("elseif {expr} then"))?;
                        self.nested(then_body)?;
                        other = else_body.as_ref();
                    } else {
                        self.line("else")?;
                        self.nested(body)?;
                        other = None;
                    }
                }
                self.line("end")
            }
            While { condition, body } => {
                let expr = self.expr(condition)?;
                self.line(&format!("while {expr} do"))?;
                self.nested(body)?;
                self.line("end")
            }
            Repeat { body, condition } => {
                self.line("repeat")?;
                self.nested(body)?;
                let expr = self.expr(condition)?;
                self.line(&format!("until {expr}"))
            }
            NumericFor {
                variable,
                initial,
                limit,
                step,
                body,
            } => {
                let mut text = format!(
                    "for {} = {}, {}",
                    self.variable(*variable)?,
                    self.expr(initial)?,
                    self.expr(limit)?
                );
                if let Some(step) = step {
                    append(&mut text, &format!(", {}", self.expr(step)?))?;
                }
                append(&mut text, " do")?;
                self.line(&text)?;
                self.nested(body)?;
                self.line("end")
            }
            GenericFor {
                variables,
                values,
                body,
            } => {
                let text = format!(
                    "for {} in {} do",
                    self.names(variables)?,
                    self.list(values)?
                );
                self.line(&text)?;
                self.nested(body)?;
                self.line("end")
            }
            Function {
                target,
                method,
                function,
            } => {
                let text = format!(
                    "function {}{}",
                    self.function_name(target, *method)?,
                    self.function_tail(function, *method)?
                );
                self.line(&text)
            }
            LocalFunction { variable, function } => {
                let text = format!(
                    "local function {}{}",
                    self.variable(*variable)?,
                    self.function_tail(function, false)?
                );
                self.line(&text)
            }
            Comment(comment) => {
                for line in comment.lines() {
                    self.line(&format!("-- {line}"))?;
                }
                Ok(())
            }
        }
    }
    fn function_name(&mut self, e: &Expr, method: bool) -> Result<String> {
        self.charge()?;
        self.depth += 1;
        let name = match e {
            Expr::Global(name) if is_identifier(name.as_bytes()) => Ok(name.clone()),
            Expr::Local(id) | Expr::Upvalue(id) => self.variable(*id),
            Expr::Index(obj, key) => match &**key {
                Expr::String(bytes) if is_identifier(bytes) => Ok(format!(
                    "{}{}{}",
                    self.function_name(obj, false)?,
                    if method { ":" } else { "." },
                    std::str::from_utf8(bytes).unwrap()
                )),
                Expr::HashName(bytes) if is_hash_identifier(bytes) => Ok(format!(
                    "{}{}@{}",
                    self.function_name(obj, false)?,
                    if method { ":" } else { "." },
                    std::str::from_utf8(bytes).unwrap()
                )),
                _ => Err(Error::new("function statement requires identifier keys")),
            },
            _ => Err(Error::new("invalid function statement target")),
        };
        self.depth -= 1;
        name
    }
    fn function_tail(&mut self, function: &Function, method: bool) -> Result<String> {
        if method && function.parameters.is_empty() {
            return Err(Error::new("method has no self parameter"));
        }
        let mut params = self.names(&function.parameters[usize::from(method)..])?;
        if function.vararg {
            if !params.is_empty() {
                params.push_str(", ");
            }
            params.push_str("...");
        }
        let mut child = Writer {
            mappings: self.mappings,
            require_paths: self.require_paths,
            program: self.program,
            output: String::new(),
            indent: self.indent + 1,
            depth: self.depth,
            work: self.work,
        };
        child.block(&function.body)?;
        self.work = child.work;
        let mut out = format!("({params})\n");
        append(&mut out, &child.output)?;
        append(&mut out, &format!("{}end", "\t".repeat(self.indent)))?;
        Ok(out)
    }
    fn list(&mut self, values: &[Expr]) -> Result<String> {
        let mut out = String::new();
        for (index, value) in values.iter().enumerate() {
            if index > 0 {
                append(&mut out, ", ")?;
            }
            let text = self.expr(value)?;
            append(&mut out, &text)?;
        }
        Ok(out)
    }
    fn expr(&mut self, e: &Expr) -> Result<String> {
        self.charge()?;
        self.depth += 1;
        let result = self.expression(e);
        self.depth -= 1;
        result
    }
    fn operand(&mut self, e: &Expr, paren: bool) -> Result<String> {
        let expr = self.expr(e)?;
        Ok(if paren { format!("({expr})") } else { expr })
    }
    fn prefix(&mut self, e: &Expr) -> Result<String> {
        self.operand(
            e,
            !matches!(
                e,
                Expr::Global(_)
                    | Expr::Local(_)
                    | Expr::Upvalue(_)
                    | Expr::Index(..)
                    | Expr::Call { .. }
                    | Expr::Paren(_)
            ),
        )
    }
    fn expression(&mut self, e: &Expr) -> Result<String> {
        use Expr::*;
        match e {
            Nil => Ok("nil".into()),
            Bool(b) => Ok(b.to_string()),
            Number(bits) => number(*bits),
            LightUserData(value) => Ok(format!("0x{value:x}hi")),
            Ui64(value) if value & 15 == 0 => Ok(format!("0x{value:x}hl")),
            Ui64(_) => Err(Error::new("unaligned UI64 has no exact hl literal")),
            XHash(value) => match self.mappings.lookup(*value) {
                Some(name) => Ok(format!("@{}", string(name.as_bytes())?)),
                None => Ok(format!("0x{value:016x}xh")),
            },
            HashName(name) if is_hash_identifier(name) => Ok(format!("@{}", string(name)?)),
            HashName(_) => Err(Error::new("invalid hash identifier")),
            String(bytes) => string(bytes),
            Vararg => Ok("...".into()),
            Global(name) => {
                if is_identifier(name.as_bytes()) {
                    Ok(name.clone())
                } else {
                    Err(Error::new("global name is not a Lua identifier"))
                }
            }
            Local(id) | Upvalue(id) => self.variable(*id),
            Paren(inner) => Ok(format!("({})", self.expr(inner)?)),
            Index(obj, key) => {
                let object = self.prefix(obj)?;
                if let String(bytes) = &**key
                    && is_identifier(bytes)
                {
                    return Ok(format!("{object}.{}", std::str::from_utf8(bytes).unwrap()));
                }
                Ok(format!("{object}[{}]", self.expr(key)?))
            }
            Call {
                function,
                method,
                args,
            } => {
                let head = self.prefix(function)?;
                // Only the literal token `require` immediately before a quoted
                // string triggers T8's path rewrite. Other calls keep strings.
                let requires = if let Some(method) = method {
                    method == "require"
                } else {
                    match function.as_ref() {
                        Global(name) => name == "require",
                        Local(id) | Upvalue(id) => self.variable(*id)? == "require",
                        Index(_, key) => matches!(key.as_ref(), String(s) if s == b"require"),
                        _ => false,
                    }
                };
                if self.require_paths
                    && requires
                    && let [String(bytes)] = args.as_slice()
                    && let Some(path) = self.mappings.require_path(bytes)
                {
                    let suffix = if method.is_some() { ":require" } else { "" };
                    return Ok(format!("{head}{suffix} {}", string(path.as_bytes())?));
                }
                let method = if let Some(method) = method {
                    if !is_identifier(method.as_bytes())
                        && !method
                            .strip_prefix('@')
                            .is_some_and(|s| is_hash_identifier(s.as_bytes()))
                    {
                        return Err(Error::new("invalid method name"));
                    }
                    format!(":{method}")
                } else {
                    std::string::String::new()
                };
                Ok(format!("{head}{method}({})", self.list(args)?))
            }
            Function(function) => Ok(format!("function {}", self.function_tail(function, false)?)),
            Table(items) => {
                if items.is_empty() {
                    return Ok("{}".into());
                }
                let mut out = std::string::String::from("{\n");
                self.indent += 1;
                for (index, item) in items.iter().enumerate() {
                    let key = match &item.key {
                        None => std::string::String::new(),
                        Some(String(bytes)) if is_identifier(bytes) => {
                            format!("{} = ", std::str::from_utf8(bytes).unwrap())
                        }
                        Some(key) => format!("[{}] = ", self.expr(key)?),
                    };
                    let value = self.expr(&item.value)?;
                    append(
                        &mut out,
                        &format!(
                            "{}{key}{value}{}\n",
                            "\t".repeat(self.indent),
                            if index + 1 < items.len() { "," } else { "" }
                        ),
                    )?;
                }
                self.indent -= 1;
                append(&mut out, &format!("{}}}", "\t".repeat(self.indent)))?;
                Ok(out)
            }
            Binary(op, l, r) => {
                let (lp, rp) = op.priority();
                Ok(format!(
                    "{} {} {}",
                    self.operand(l, lp > right_binding(l))?,
                    op.text(),
                    self.operand(r, left_binding(r) <= rp)?
                ))
            }
            Concat(parts) => {
                let mut out = std::string::String::new();
                for (index, part) in parts.iter().enumerate() {
                    let last = index + 1 == parts.len();
                    let paren = matches!(part, Concat(_) | Binary(super::ast::Binary::Concat, ..))
                        || if last {
                            left_binding(part) <= 4
                        } else {
                            5 > right_binding(part)
                        };
                    if index > 0 {
                        append(&mut out, " .. ")?;
                    }
                    append(&mut out, &self.operand(part, paren)?)?;
                }
                Ok(out)
            }
            Unary(op, inner) => {
                let text = self.operand(
                    inner,
                    matches!(inner.as_ref(),Binary(op,..) if op.priority().0<=8)
                        || matches!(inner.as_ref(), Concat(_)),
                )?;
                Ok(match op {
                    super::ast::Unary::Not => format!("not {text}"),
                    super::ast::Unary::Len => format!("#{text}"),
                    super::ast::Unary::Neg => {
                        format!("-{}{text}", if text.starts_with('-') { " " } else { "" })
                    }
                })
            }
        }
    }
}

fn right_binding(e: &Expr) -> u8 {
    match e {
        Expr::Binary(op, ..) => op.priority().1,
        Expr::Concat(_) => 4,
        Expr::Unary(..) => 8,
        Expr::Number(bits) if f32::from_bits(*bits).is_sign_negative() => 8,
        _ => u8::MAX,
    }
}
fn left_binding(e: &Expr) -> u8 {
    match e {
        Expr::Binary(op, ..) => op.priority().0,
        Expr::Concat(_) => 5,
        _ => u8::MAX,
    }
}
