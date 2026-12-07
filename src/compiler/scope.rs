//! Lexical binding analysis. Binding IDs remain stable across shadowing.
use super::parser::{Block, Expr, Statement};
use crate::{Error, Result};

/// Stable index into [`Analysis::bindings`], independent of name shadowing.
pub type BindingId = usize;
/// A local declaration owned by one function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    /// Stable index of this declaration in the analysis binding table.
    pub id: BindingId,
    /// Original local name as source bytes.
    pub name: Vec<u8>,
    /// Index of the function owning this declaration.
    pub function: usize,
}
/// A name occurrence resolved to a local binding or an unbound global.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameUse {
    pub name: Vec<u8>,
    /// Resolved local/captured identity, or None for a global name.
    pub binding: Option<BindingId>,
}
/// Local declarations, captures and name uses for one lexical function.
#[derive(Debug, Default)]
pub struct Function {
    /// Enclosing function index, or None for the main function.
    pub parent: Option<usize>,
    /// Local binding identities declared in this function.
    pub locals: Vec<BindingId>,
    /// Bindings captured from enclosing functions.
    pub captures: Vec<BindingId>,
    /// Name occurrences resolved in traversal order.
    pub uses: Vec<NameUse>,
}
/// Whole-source lexical analysis, with the main function at index zero.
#[derive(Debug, Default)]
pub struct Analysis {
    /// All local declarations, indexed by stable binding identity.
    pub bindings: Vec<Binding>,
    /// Functions in analysis traversal order, with the main function first.
    pub functions: Vec<Function>,
}
#[derive(Default)]
struct Scope {
    bindings: Vec<BindingId>,
    locals: usize,
}
struct Frame {
    id: usize,
    scopes: Vec<Scope>,
    loops: usize,
    vararg: bool,
}
struct Analyzer<const RECORD: bool> {
    result: Analysis,
    frames: Vec<Frame>,
    depth: usize,
}

/// Resolve declarations and captures while checking lexical legality.
/// Rejects invalid break/vararg uses, excessive active locals and nesting
/// limits. Consumes no bytecode and does not allocate runtime registers.
pub fn analyze(block: &Block) -> Result<Analysis> {
    let mut a = Analyzer::<true> {
        result: Analysis::default(),
        frames: Vec::new(),
        depth: 0,
    };
    a.function(&[], true, block)?;
    Ok(a.result)
}
/// Check lexical legality without building binding, capture or name-use tables.
/// Uses the same traversal and limits as [`analyze`], retaining only function
/// context and local counts. The code generator resolves names independently.
pub fn validate(block: &Block) -> Result<()> {
    let mut a = Analyzer::<false> {
        result: Analysis::default(),
        frames: Vec::new(),
        depth: 0,
    };
    a.function(&[], true, block)
}
impl<const RECORD: bool> Analyzer<RECORD> {
    fn frame(&mut self) -> &mut Frame {
        self.frames.last_mut().unwrap()
    }
    fn declare(&mut self, name: &[u8]) -> Result<()> {
        let f = self.frames.last().unwrap();
        if f.scopes.iter().map(|s| s.locals).sum::<usize>() >= 200 {
            return Err(Error::new("more than 200 active local variables"));
        }
        if RECORD {
            let function = f.id;
            let id = self.result.bindings.len();
            self.result.bindings.push(Binding {
                id,
                name: name.to_vec(),
                function,
            });
            self.result.functions[function].locals.push(id);
            self.frame().scopes.last_mut().unwrap().bindings.push(id);
        }
        self.frame().scopes.last_mut().unwrap().locals += 1;
        Ok(())
    }
    fn name(&mut self, name: &[u8]) {
        let mut resolved = None;
        for (frame_index, f) in self.frames.iter().enumerate().rev() {
            for scope in f.scopes.iter().rev() {
                if let Some(&binding) = scope
                    .bindings
                    .iter()
                    .rev()
                    .find(|&&id| self.result.bindings[id].name == name)
                {
                    resolved = Some((frame_index, binding));
                    break;
                }
            }
            if resolved.is_some() {
                break;
            }
        }
        let current = self.frames.last().unwrap().id;
        self.result.functions[current].uses.push(NameUse {
            name: name.to_vec(),
            binding: resolved.map(|(_, id)| id),
        });
        if let Some((owner, binding)) = resolved {
            for frame in &self.frames[owner + 1..] {
                let captures = &mut self.result.functions[frame.id].captures;
                if !captures.contains(&binding) {
                    captures.push(binding);
                }
            }
        }
    }
    fn function(&mut self, params: &[Vec<u8>], vararg: bool, body: &Block) -> Result<()> {
        if self.frames.len() >= 128 {
            return Err(Error::new("function nesting limit exceeded"));
        }
        let id = self.result.functions.len();
        if RECORD {
            self.result.functions.push(Function {
                parent: self.frames.last().map(|f| f.id),
                ..Function::default()
            });
        }
        self.frames.push(Frame {
            id,
            scopes: vec![Scope::default()],
            loops: 0,
            vararg,
        });
        for p in params {
            self.declare(p)?;
        }
        self.block(body, false)?;
        self.frames.pop();
        Ok(())
    }
    fn expr(&mut self, e: &Expr) -> Result<()> {
        if self.depth >= 256 {
            return Err(Error::new("expression nesting limit exceeded"));
        }
        self.depth += 1;
        let result = (|| {
            match e {
                Expr::Name(n) if RECORD => self.name(n),
                Expr::Vararg if !self.frames.last().unwrap().vararg => {
                    return Err(Error::new("cannot use ... outside a vararg function"));
                }
                Expr::Group(e) | Expr::Unary(_, e) => self.expr(e)?,
                Expr::Binary(_, a, b) | Expr::Index(a, b) => {
                    self.expr(a)?;
                    self.expr(b)?;
                }
                Expr::Call { function, args, .. } => {
                    self.expr(function)?;
                    for a in args {
                        self.expr(a)?;
                    }
                }
                Expr::Table(fields) => {
                    for (key, value) in fields {
                        if let Some(k) = key {
                            self.expr(k)?;
                        }
                        self.expr(value)?;
                    }
                }
                Expr::Function {
                    params,
                    vararg,
                    body,
                } => self.function(params, *vararg, body)?,
                _ => {}
            }
            Ok(())
        })();
        self.depth -= 1;
        result
    }
    fn expressions(&mut self, values: &[Expr]) -> Result<()> {
        for e in values {
            self.expr(e)?;
        }
        Ok(())
    }
    fn block(&mut self, body: &Block, scoped: bool) -> Result<()> {
        if self.depth >= 256 {
            return Err(Error::new("block nesting limit exceeded"));
        }
        self.depth += 1;
        if scoped {
            self.frame().scopes.push(Scope::default());
        }
        for s in body {
            self.statement(s)?;
        }
        if scoped {
            self.frame().scopes.pop();
        }
        self.depth -= 1;
        Ok(())
    }
    fn loop_block(&mut self, body: &Block) -> Result<()> {
        self.frame().loops += 1;
        self.block(body, true)?;
        self.frame().loops -= 1;
        Ok(())
    }
    fn statement(&mut self, s: &Statement) -> Result<()> {
        match s {
            Statement::Local(names, values) => {
                self.expressions(values)?;
                for n in names {
                    self.declare(n)?;
                }
            }
            Statement::LocalFunction(name, f) => {
                self.declare(name)?;
                self.expr(f)?;
            }
            Statement::Assign(targets, values) => {
                self.expressions(targets)?;
                self.expressions(values)?;
            }
            Statement::Function(target, value, _) => {
                self.expr(target)?;
                self.expr(value)?;
            }
            Statement::Call(e) => self.expr(e)?,
            Statement::Return(values) => self.expressions(values)?,
            Statement::Break => {
                if self.frames.last().unwrap().loops == 0 {
                    return Err(Error::new("break outside a loop"));
                }
            }
            Statement::Do(body) => self.block(body, true)?,
            Statement::While(condition, body) => {
                self.expr(condition)?;
                self.loop_block(body)?;
            }
            Statement::Repeat(body, condition) => {
                self.frame().loops += 1;
                self.frame().scopes.push(Scope::default());
                self.block(body, false)?;
                self.expr(condition)?;
                self.frame().scopes.pop();
                self.frame().loops -= 1;
            }
            Statement::If(branches, otherwise) => {
                for (condition, body) in branches {
                    self.expr(condition)?;
                    self.block(body, true)?;
                }
                if let Some(body) = otherwise {
                    self.block(body, true)?;
                }
            }
            Statement::NumericFor(name, start, end, step, body) => {
                self.expr(start)?;
                self.expr(end)?;
                if let Some(e) = step {
                    self.expr(e)?;
                }
                self.frame().scopes.push(Scope::default());
                self.declare(name)?;
                self.loop_block(body)?;
                self.frame().scopes.pop();
            }
            Statement::GenericFor(names, values, body) => {
                self.expressions(values)?;
                self.frame().scopes.push(Scope::default());
                for n in names {
                    self.declare(n)?;
                }
                self.loop_block(body)?;
                self.frame().scopes.pop();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_does_not_retain_analysis_tables() {
        let tree = super::super::parser::parse(
            b"local x=x local function f() return function() return x,f end end",
            false,
        )
        .unwrap();
        let mut validator = Analyzer::<false> {
            result: Analysis::default(),
            frames: Vec::new(),
            depth: 0,
        };
        validator.function(&[], true, &tree).unwrap();
        assert!(validator.result.bindings.is_empty());
        assert!(validator.result.functions.is_empty());
        assert!(validator.frames.is_empty());
    }
}
