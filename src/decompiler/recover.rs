//! Initial straight-line pending-value/local recovery from FunctionDecompiler.cs/Exec.cs.
//! Control-flow and closure reconstruction remain explicit unsupported cases.
use super::{
    analysis::Function as Analysis,
    ast::*,
    instruction::{Instruction, Op},
};
use crate::{
    Error, Result,
    bytecode::{Constant, MAX_DEPTH, Prototype},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone)]
struct Pending {
    expression: Expr,
    start: usize,
    statement: usize,
    single: bool,
    open: bool,
    method: Option<String>,
    self_object: bool,
}
struct Value {
    expression: Expr,
    pending: Option<Pending>,
}

struct TableInfo {
    hash_limit: u64,
    hashes: u64,
    definition: usize,
    absorbed: usize,
}
impl Value {
    fn start(&self, pc: usize) -> usize {
        self.pending.as_ref().map_or(pc, |p| p.start)
    }
    fn truncated(self) -> Expr {
        if self.pending.as_ref().is_some_and(|p| p.single) {
            Expr::Paren(Box::new(self.expression))
        } else {
            self.expression
        }
    }
}

pub(super) fn recover(p: &Prototype, analysis: &Analysis) -> Result<Program> {
    if p.parameters != 0 || p.upvalues != 0 {
        return Err(Error::new(
            "main chunk has parameters or upvalues; exact source recovery is unsupported",
        ));
    }
    let mut e = Engine {
        prototype: p,
        analysis,
        variables: vec![],
        locals: vec![],
        pending: BTreeMap::new(),
        statements: vec![],
        globals: BTreeSet::new(),
        tables: BTreeMap::new(),
        work: super::analysis::MAX_WORK,
    };
    for i in &analysis.code {
        if matches!(i.op, Op::GetGlobal | Op::SetGlobal) {
            e.globals.insert(e.name(i.bx)?);
        }
    }
    let Some(last) = analysis.code.last() else {
        return Err(Error::new("cannot reconstruct an empty instruction stream"));
    };
    if last.op != Op::Return || last.b != 1 {
        return Err(Error::new(
            "function must end with an implicit zero-value RETURN",
        ));
    }
    let mut pc = 0;
    while pc + 1 < analysis.code.len() {
        pc = e
            .exec(pc)
            .map_err(|err| Error::new(format!("main instruction {pc}: {err}")))?;
    }
    e.promote_all()?;
    Ok(Program {
        variables: e.variables,
        main: Function {
            parameters: vec![],
            vararg: p.vararg & 2 != 0,
            body: e.statements,
        },
    })
}

struct Engine<'a> {
    prototype: &'a Prototype,
    analysis: &'a Analysis,
    variables: Vec<Variable>,
    locals: Vec<VariableId>,
    pending: BTreeMap<u16, Pending>,
    statements: Block,
    globals: BTreeSet<String>,
    tables: BTreeMap<u16, TableInfo>,
    work: usize,
}
impl Engine<'_> {
    fn charge(&mut self, n: usize) -> Result<()> {
        self.work = self
            .work
            .checked_sub(n)
            .ok_or_else(|| Error::new("source recovery work limit exceeded"))?;
        Ok(())
    }
    fn constant(&self, index: u32) -> Result<Expr> {
        Ok(
            match self
                .prototype
                .constants
                .get(index as usize)
                .ok_or_else(|| Error::new("constant out of bounds"))?
            {
                Constant::Nil => Expr::Nil,
                Constant::Boolean(v) => Expr::Bool(*v != 0),
                Constant::Number(bits) => Expr::Number(*bits),
                Constant::String(Some(bytes)) => Expr::String(bytes[..bytes.len() - 1].to_vec()),
                _ => {
                    return Err(Error::new(
                        "constant kind has no supported exact Lua expression",
                    ));
                }
            },
        )
    }
    fn name(&self, index: u32) -> Result<String> {
        let Expr::String(bytes) = self.constant(index)? else {
            return Err(Error::new("name is not a string"));
        };
        if !super::writer::is_identifier(&bytes) {
            return Err(Error::new("name is not a Lua identifier"));
        }
        Ok(String::from_utf8(bytes).unwrap())
    }
    fn local(&mut self, register: u16) -> VariableId {
        let mut name = format!("f0_local{register}");
        while self.globals.contains(&name) {
            name.push('_');
        }
        let id = self.variables.len();
        self.variables.push(Variable {
            name,
            register,
            fixed: false,
        });
        id
    }
    fn insert(&mut self, index: usize, statement: Statement) {
        let index = index.min(self.statements.len());
        self.statements.insert(index, statement);
        for pending in self.pending.values_mut() {
            if pending.statement >= index {
                pending.statement += 1;
            }
        }
    }
    fn promote(&mut self, upto: u16) -> Result<()> {
        let registers: Vec<_> = self.pending.range(..=upto).map(|(&r, _)| r).collect();
        for register in registers {
            self.close_table(register, false)?;
            let Some(p) = self.pending.remove(&register) else {
                continue;
            };
            if p.open {
                return Err(Error::new("cannot declare an open multi-result value"));
            }
            if p.method.is_some() || p.self_object {
                return Err(Error::new("cannot declare SELF temporaries"));
            }
            if usize::from(register) != self.locals.len() {
                return Err(Error::new(
                    "local register gap or overlapping pending value",
                ));
            }
            let id = self.local(register);
            self.locals.push(id);
            let values = if p.expression == Expr::Nil {
                vec![]
            } else {
                vec![p.expression]
            };
            self.insert(
                p.statement,
                Statement::Local {
                    variables: vec![id],
                    values,
                },
            );
        }
        Ok(())
    }
    fn promote_all(&mut self) -> Result<()> {
        if let Some((&top, _)) = self.pending.last_key_value() {
            self.promote(top)?;
        }
        Ok(())
    }
    fn take(&mut self, register: u16) -> Result<Value> {
        self.close_table(register, false)?;
        if let Some(p) = self.pending.remove(&register) {
            return Ok(Value {
                expression: p.expression.clone(),
                pending: Some(p),
            });
        }
        if let Some(&id) = self.locals.get(usize::from(register)) {
            return Ok(Value {
                expression: Expr::Local(id),
                pending: None,
            });
        }
        Err(Error::new(format!("read of unknown register R{register}")))
    }
    fn rk(&mut self, value: u16) -> Result<Value> {
        if Instruction::is_constant(value) {
            Ok(Value {
                expression: self.constant((value & 255).into())?,
                pending: None,
            })
        } else {
            self.take(value)
        }
    }
    fn push(
        &mut self,
        register: u16,
        expression: Expr,
        pc: usize,
        start: usize,
        single: bool,
        open: bool,
    ) -> Result<()> {
        expression_depth(&expression, 0)?;
        let tables: Vec<_> = self.tables.range(register..).map(|(&r, _)| r).collect();
        for r in tables {
            self.close_table(r, true)?;
        }
        if let Some(&id) = self.locals.get(usize::from(register)) {
            return self.statement(Statement::Assign {
                targets: vec![Expr::Local(id)],
                values: vec![expression],
            });
        }
        if let Some((&top, _)) = self.pending.last_key_value()
            && top >= register
        {
            self.promote(top)?;
            if let Some(&id) = self.locals.get(usize::from(register)) {
                return self.statement(Statement::Assign {
                    targets: vec![Expr::Local(id)],
                    values: vec![expression],
                });
            }
        }
        self.pending.insert(
            register,
            Pending {
                expression,
                start,
                statement: self.statements.len(),
                single,
                open,
                method: None,
                self_object: false,
            },
        );
        if self.analysis.use_count(pc, register) != 1
            && !matches!(self.pending[&register].expression, Expr::Table(_))
        {
            self.promote(register)?;
        }
        Ok(())
    }
    fn statement(&mut self, statement: Statement) -> Result<()> {
        let tables: Vec<_> = self.tables.keys().copied().collect();
        for r in tables {
            self.close_table(r, true)?;
        }
        self.promote_all()?;
        self.statements.push(statement);
        Ok(())
    }
    fn first_write(&mut self, from: usize) -> Result<Option<u16>> {
        for pc in from..self.analysis.code.len() {
            self.charge(1)?;
            let i = self.analysis.code[pc];
            if i.op == Op::Data
                || i.is_test()
                || matches!(i.op, Op::Jump | Op::Return | Op::TailCall | Op::Close)
            {
                continue;
            }
            if matches!(i.op, Op::ForLoop | Op::TForLoop) {
                return Ok(None);
            }
            let writes = &self.analysis.writes[pc];
            if writes.iter().all(|&r| usize::from(r) < self.locals.len()) {
                continue;
            }
            return Ok(writes.iter().copied().min());
        }
        Ok(None)
    }
    fn prepare(&mut self, pc: usize, dest: Option<u16>) -> Result<()> {
        let i = self.analysis.code[pc];
        let reads: BTreeSet<_> = self.analysis.reads[pc]
            .iter()
            .copied()
            .filter(|r| self.pending.contains_key(r))
            .collect();
        if reads.is_empty() {
            return Ok(());
        }
        let mut promote = None;
        let constructor = matches!(i.op, Op::SetField | Op::SetTable | Op::SetList)
            && self.tables.contains_key(&i.a);
        let statement_end = !constructor
            && (matches!(
                i.op,
                Op::SetGlobal | Op::SetUpvalue | Op::SetField | Op::SetTable
            ) || (i.op == Op::Call && i.c == 1)
                || dest.is_some_and(|d| usize::from(d) < self.locals.len()));
        let first = if statement_end {
            self.first_write(self.analysis.next(pc))?
        } else {
            None
        };
        for &r in &reads {
            if constructor && r == i.a {
                continue;
            }
            let p = &self.pending[&r];
            let constant = matches!(
                p.expression,
                Expr::Nil | Expr::Bool(_) | Expr::Number(_) | Expr::String(_)
            ) && self.prototype.constants.len() <= 256;
            let fold_risk = match i.op {
                Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Mod | Op::Pow => constant,
                Op::SetField => r == i.c && constant,
                Op::SetTable => r != i.a && (r == i.b || r == i.c) && constant,
                Op::GetTable | Op::SelfOp => r == i.c && constant,
                Op::Unm => matches!(p.expression, Expr::Number(_)),
                Op::Not => constant || matches!(p.expression, Expr::Unary(Unary::Not, _)),
                _ => false,
            };
            if self.pending.keys().any(|&u| u > r && !reads.contains(&u))
                || dest.is_some_and(|d| r < d && usize::from(d) >= self.locals.len())
                || first.is_some_and(|fw| r < fw && usize::from(fw) > self.locals.len())
                || fold_risk
                || (constructor && r < i.a)
            {
                promote = Some(promote.map_or(r, |old: u16| old.max(r)));
            }
        }
        if let Some(r) = promote {
            self.promote(r)?;
        }
        Ok(())
    }
    fn exec(&mut self, pc: usize) -> Result<usize> {
        self.charge(1)?;
        use Op::*;
        let i = self.analysis.code[pc];
        let next = self.analysis.next(pc);
        let tables: Vec<_> = self.tables.keys().copied().collect();
        for register in tables {
            let item = matches!(i.op, SetField | SetTable | SetList) && i.a == register;
            if !item
                && (self.analysis.reads[pc].contains(&register)
                    || self.analysis.writes[pc].iter().any(|&w| w <= register))
            {
                self.close_table(register, true)?;
            }
        }
        match i.op {
            Data => {}
            Move => {
                self.prepare(pc, Some(i.a))?;
                let v = self.take(i.b)?;
                let start = v.start(pc);
                self.push(i.a, v.expression, pc, start, false, false)?;
            }
            LoadK => self.push(i.a, self.constant(i.bx)?, pc, pc, false, false)?,
            LoadBool if i.c == 0 => self.push(i.a, Expr::Bool(i.b != 0), pc, pc, false, false)?,
            LoadNil => {
                for r in i.a..=i.b {
                    self.push(r, Expr::Nil, pc, pc, false, false)?;
                }
            }
            GetGlobal => self.push(i.a, Expr::Global(self.name(i.bx)?), pc, pc, false, false)?,
            GetField | GetTable => {
                self.prepare(pc, Some(i.a))?;
                let key = if i.op == GetField {
                    Value {
                        expression: self.constant(i.c.into())?,
                        pending: None,
                    }
                } else {
                    self.rk(i.c)?
                };
                let obj = self.take(i.b)?;
                let start = obj.start(pc).min(key.start(pc));
                self.push(
                    i.a,
                    Expr::Index(Box::new(obj.expression), Box::new(key.expression)),
                    pc,
                    start,
                    false,
                    false,
                )?;
            }
            SetGlobal => {
                self.prepare(pc, None)?;
                let v = self.take(i.a)?;
                self.statement(Statement::Assign {
                    targets: vec![Expr::Global(self.name(i.bx)?)],
                    values: vec![v.expression],
                })?;
            }
            SetField | SetTable => {
                self.prepare(pc, None)?;
                if self
                    .tables
                    .get(&i.a)
                    .is_some_and(|t| t.hashes < t.hash_limit)
                {
                    let value = self.rk(i.c)?;
                    let key = if i.op == SetField {
                        Value {
                            expression: self.constant(i.b.into())?,
                            pending: None,
                        }
                    } else {
                        self.rk(i.b)?
                    };
                    let sequence = key.start(pc).min(value.start(pc));
                    self.table_item(
                        i.a,
                        TableItem {
                            key: Some(key.expression),
                            value: value.expression,
                            sequence,
                        },
                    )?;
                    let table = self.tables.get_mut(&i.a).unwrap();
                    table.hashes += 1;
                    table.absorbed += 1;
                    return Ok(next);
                }
                self.close_table(i.a, true)?;
                let v = self.rk(i.c)?;
                let key = if i.op == SetField {
                    self.constant(i.b.into())?
                } else {
                    self.rk(i.b)?.expression
                };
                let obj = self.take(i.a)?.expression;
                self.statement(Statement::Assign {
                    targets: vec![Expr::Index(Box::new(obj), Box::new(key))],
                    values: vec![v.expression],
                })?;
            }
            Add | Sub | Mul | Div | Mod | Pow => {
                self.prepare(pc, Some(i.a))?;
                let r = self.rk(i.c)?;
                let l = self.rk(i.b)?;
                let start = l.start(pc).min(r.start(pc));
                let op = match i.op {
                    Add => Binary::Add,
                    Sub => Binary::Sub,
                    Mul => Binary::Mul,
                    Div => Binary::Div,
                    Mod => Binary::Mod,
                    _ => Binary::Pow,
                };
                self.push(
                    i.a,
                    Expr::Binary(op, Box::new(l.expression), Box::new(r.expression)),
                    pc,
                    start,
                    false,
                    false,
                )?;
            }
            Unm | Not | Len => {
                self.prepare(pc, Some(i.a))?;
                let v = self.take(i.b)?;
                let start = v.start(pc);
                let op = match i.op {
                    Unm => Unary::Neg,
                    Not => Unary::Not,
                    _ => Unary::Len,
                };
                self.push(
                    i.a,
                    Expr::Unary(op, Box::new(v.expression)),
                    pc,
                    start,
                    false,
                    false,
                )?;
            }
            Concat => {
                self.prepare(pc, Some(i.a))?;
                let mut parts = vec![];
                let mut start = pc;
                for r in (i.b..=i.c).rev() {
                    let v = self.take(r)?;
                    start = start.min(v.start(pc));
                    parts.push(v.expression);
                }
                parts.reverse();
                self.push(i.a, Expr::Concat(parts), pc, start, false, false)?;
            }
            SelfOp => {
                self.prepare(pc, Some(i.a))?;
                let key = self.rk(i.c)?;
                let Expr::String(key) = key.expression else {
                    return Err(Error::new("SELF key is not a name"));
                };
                if !super::writer::is_identifier(&key) {
                    return Err(Error::new("SELF key is not an identifier"));
                }
                let v = self.take(i.b)?;
                let start = v.start(pc);
                if self.pending.keys().any(|&r| r >= i.a) {
                    self.promote_all()?;
                }
                let p = Pending {
                    expression: v.expression,
                    start,
                    statement: self.statements.len(),
                    single: false,
                    open: false,
                    method: Some(String::from_utf8(key).unwrap()),
                    self_object: false,
                };
                self.pending.insert(i.a, p.clone());
                self.pending.insert(
                    i.a + 1,
                    Pending {
                        method: None,
                        self_object: true,
                        ..p
                    },
                );
            }
            Call | TailCall => return self.call(pc, i.op == TailCall),
            NewTable => {
                self.push(i.a, Expr::Table(vec![]), pc, pc, false, false)?;
                if self.pending.contains_key(&i.a) {
                    self.tables.insert(
                        i.a,
                        TableInfo {
                            hash_limit: fb2int(i.c),
                            hashes: 0,
                            definition: pc,
                            absorbed: 0,
                        },
                    );
                }
            }
            SetList => {
                if !self.tables.contains_key(&i.a) {
                    return Err(Error::new("SETLIST targets a closed constructor"));
                }
                self.prepare(pc, None)?;
                let last = if i.b == 0 {
                    self.analysis.multret_base[pc]
                        .ok_or_else(|| Error::new("SETLIST has no open value producer"))?
                } else {
                    i.a + i.b
                };
                let mut items = vec![];
                for r in (i.a + 1..=last).rev() {
                    let value = self.take(r)?;
                    let sequence = value.start(pc);
                    let value = if r == last && i.b != 0 {
                        value.truncated()
                    } else {
                        value.expression
                    };
                    items.push(TableItem {
                        key: None,
                        value,
                        sequence,
                    });
                }
                items.reverse();
                for item in items {
                    self.table_item(i.a, item)?;
                }
                self.tables.get_mut(&i.a).unwrap().absorbed += 1;
                if i.b == 0 {
                    self.close_table(i.a, true)?;
                }
            }
            Vararg => match i.b {
                0 => self.push(i.a, Expr::Vararg, pc, pc, false, true)?,
                2 => self.push(i.a, Expr::Vararg, pc, pc, true, false)?,
                n if n > 2 => self.group(i.a, n - 1, Expr::Vararg)?,
                _ => return Err(Error::new("zero-result VARARG recovery is not implemented")),
            },
            Return => {
                self.prepare(pc, None)?;
                let mut values = vec![];
                if i.b != 1 {
                    let last = if i.b == 0 {
                        self.analysis.multret_base[pc]
                            .ok_or_else(|| Error::new("RETURN has no open result producer"))?
                    } else {
                        i.a + i.b - 2
                    };
                    for r in (i.a..=last).rev() {
                        let v = self.take(r)?;
                        let e = if r == last {
                            v.truncated()
                        } else {
                            v.expression
                        };
                        values.push(e);
                    }
                    values.reverse();
                }
                self.statement(Statement::Return(values))?;
            }
            other => {
                return Err(Error::new(format!(
                    "{other:?} source reconstruction is not implemented yet"
                )));
            }
        }
        Ok(next)
    }
    fn group(&mut self, base: u16, count: u16, expression: Expr) -> Result<()> {
        // A fixed multi-result group is conservatively represented as a local declaration.
        self.promote_all()?;
        if usize::from(base) != self.locals.len() {
            return Err(Error::new(
                "multi-result group does not begin at the local boundary",
            ));
        }
        let mut variables = vec![];
        for r in base..base + count {
            let id = self.local(r);
            self.locals.push(id);
            variables.push(id);
        }
        self.statements.push(Statement::Local {
            variables,
            values: vec![expression],
        });
        Ok(())
    }

    fn table_item(&mut self, register: u16, item: TableItem) -> Result<()> {
        if let Some(key) = &item.key {
            expression_depth(key, 1)?;
        }
        expression_depth(&item.value, 1)?;
        let p = self
            .pending
            .get_mut(&register)
            .ok_or_else(|| Error::new("constructor has no pending table"))?;
        let Expr::Table(items) = &mut p.expression else {
            return Err(Error::new("constructor register is not a table expression"));
        };
        items.push(item);
        Ok(())
    }
    fn close_table(&mut self, register: u16, decide: bool) -> Result<()> {
        if let Some(table) = self.tables.remove(&register) {
            if let Some(p) = self.pending.get_mut(&register)
                && let Expr::Table(items) = &mut p.expression
            {
                items.sort_by_key(|item| item.sequence);
            }
            if decide
                && self.pending.contains_key(&register)
                && self
                    .analysis
                    .use_count(table.definition, register)
                    .saturating_sub(table.absorbed)
                    != 1
            {
                self.promote(register)?;
            }
        }
        Ok(())
    }
    fn call(&mut self, pc: usize, tail: bool) -> Result<usize> {
        let i = self.analysis.code[pc];
        let mut next = self.analysis.next(pc);
        if usize::from(i.a) < self.locals.len() {
            return Err(Error::new("call base below active locals"));
        }
        self.prepare(pc, Some(i.a))?;
        let p = self
            .pending
            .get(&i.a)
            .cloned()
            .ok_or_else(|| Error::new("call function is not pending"))?;
        let first = i.a + if p.method.is_some() { 2 } else { 1 };
        let last = if i.b == 0 {
            self.analysis.multret_base[pc]
                .ok_or_else(|| Error::new("call has no open argument producer"))?
        } else {
            i.a + i.b - 1
        };
        let mut args = vec![];
        for r in (first..=last).rev() {
            let v = self.take(r)?;
            args.push(if r == last && i.b != 0 {
                v.truncated()
            } else {
                v.expression
            });
        }
        args.reverse();
        if p.method.is_some() {
            self.take(i.a + 1)?;
        }
        let function = self.take(i.a)?.expression;
        let call = Expr::Call {
            function: Box::new(function),
            method: p.method,
            args,
        };
        if tail {
            self.statement(Statement::Return(vec![call]))?;
            if self
                .analysis
                .code
                .get(next)
                .is_some_and(|i| i.op == Op::Return)
            {
                next = self.analysis.next(next);
            }
        } else {
            match i.c {
                0 => self.push(i.a, call, pc, p.start, false, true)?,
                1 => self.statement(Statement::Call(call))?,
                2 => self.push(i.a, call, pc, p.start, true, false)?,
                n => self.group(i.a, n - 1, call)?,
            }
        }
        Ok(next)
    }
}

fn expression_depth(e: &Expr, depth: usize) -> Result<()> {
    if depth >= MAX_DEPTH {
        return Err(Error::new("recovered expression nesting limit exceeded"));
    }
    match e {
        Expr::Paren(e) | Expr::Unary(_, e) => expression_depth(e, depth + 1)?,
        Expr::Index(l, r) | Expr::Binary(_, l, r) => {
            expression_depth(l, depth + 1)?;
            expression_depth(r, depth + 1)?;
        }
        Expr::Call { function, args, .. } => {
            expression_depth(function, depth + 1)?;
            for e in args {
                expression_depth(e, depth + 1)?;
            }
        }
        Expr::Concat(parts) => {
            for e in parts {
                expression_depth(e, depth + 1)?;
            }
        }
        Expr::Table(items) => {
            for item in items {
                if let Some(key) = &item.key {
                    expression_depth(key, depth + 1)?;
                }
                expression_depth(&item.value, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn fb2int(value: u16) -> u64 {
    let exponent = (value >> 3) & 31;
    if exponent == 0 {
        u64::from(value)
    } else {
        u64::from((value & 7) + 8) << (exponent - 1)
    }
}
