//! Pending-value/local recovery, conditionals and loop structuring.
//! Closure/upvalue recovery shares stable variable identities across functions.
use super::{
    analysis::Function as Analysis,
    ast::*,
    instruction::{Instruction, Op},
    names::{self, Constraint},
};
use crate::{
    Error, Result,
    bytecode::{Constant, MAX_DEPTH, MAX_ITEMS, Prototype},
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
    uses: usize,
}
struct Value {
    expression: Expr,
    pending: Option<Pending>,
}

#[derive(Clone)]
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

pub(super) fn recover(p: &Prototype, analysis: &Analysis, identity: &str) -> Result<Program> {
    if p.parameters != 0 || p.upvalues != 0 {
        return Err(Error::new(
            "main chunk has parameters or upvalues; exact source recovery is unsupported",
        ));
    }
    let mut context = Context {
        variables: vec![],
        globals: BTreeSet::new(),
        constraints: BTreeMap::new(),
        hashes: BTreeMap::new(),
        next_function: 0,
        identity: identity.into(),
        anon_hash: crate::hash::function_hash(identity, None),
        work: super::analysis::MAX_WORK,
        value_depth: 0,
        used_names: BTreeSet::new(),
    };
    collect_globals(p, &mut context.globals)?;
    context.used_names = context.globals.clone();
    let mut main = recover_function(p, analysis, vec![], &mut context)?;
    names::solve(
        &mut context.variables,
        identity,
        &context.constraints,
        &context.globals,
        &mut context.work,
    )?;
    resolve_method_statements(&mut main.body, &mut context, 0)?;
    Ok(Program {
        variables: context.variables,
        main,
    })
}

#[derive(Clone)]
struct Context {
    variables: Vec<Variable>,
    globals: BTreeSet<String>,
    constraints: BTreeMap<VariableId, Vec<Constraint>>,
    hashes: BTreeMap<usize, u32>,
    next_function: usize,
    identity: String,
    anon_hash: u32,
    work: usize,
    value_depth: usize,
    used_names: BTreeSet<String>,
}

fn collect_globals(p: &Prototype, globals: &mut BTreeSet<String>) -> Result<()> {
    for &raw in &p.code {
        let i = Instruction::decode(raw)?;
        if matches!(i.op, Op::GetGlobal | Op::SetGlobal) {
            let Some(Constant::String(Some(bytes))) = p.constants.get(i.bx as usize) else {
                return Err(Error::new("global name is not a string"));
            };
            let bytes = &bytes[..bytes.len() - 1];
            if !super::writer::is_identifier(bytes) {
                return Err(Error::new("global name is not a Lua identifier"));
            }
            globals.insert(String::from_utf8(bytes.to_vec()).unwrap());
        }
    }
    for child in &p.children {
        collect_globals(child, globals)?;
    }
    Ok(())
}

fn recover_function(
    p: &Prototype,
    analysis: &Analysis,
    upvalues: Vec<VariableId>,
    context: &mut Context,
) -> Result<Function> {
    if !matches!(p.vararg, 0 | 2) {
        return Err(Error::new(
            "unsupported vararg flags for exact source recovery",
        ));
    }
    let hash = p.hash.ok_or_else(|| {
        Error::new("function without a name hash cannot be reproduced by the source compiler")
    })?;
    let id = context.next_function;
    context.next_function += 1;
    context.hashes.insert(id, hash);
    let mut e = Engine {
        prototype: p,
        analysis,
        context,
        function_id: id,
        local_start: p.parameters as usize,
        upvalues,
        locals: vec![],
        block_start_locals: p.parameters as usize,
        block_end: analysis.code.len().saturating_sub(1),
        pending: BTreeMap::new(),
        statements: vec![],
        tables: BTreeMap::new(),
        declarations: vec![],
        loop_exit: None,
        iterator_call: None,
        value_mode: false,
        value_target: None,
    };
    for register in 0..p.parameters as u16 {
        let var = e.new_variable(format!("f{id}_arg{register}"), register, false)?;
        e.locals.push(var);
    }
    let parameters = e.locals.clone();
    let Some(last) = analysis.code.last() else {
        return Err(Error::new("cannot reconstruct an empty instruction stream"));
    };
    if last.op != Op::Return || last.b != 1 {
        return Err(Error::new(
            "function must end with an implicit zero-value RETURN",
        ));
    }
    e.block(0, analysis.code.len() - 1, 0)?;
    e.promote_all()?;
    Ok(Function {
        id,
        parameters,
        vararg: p.vararg & 2 != 0,
        body: e.statements,
    })
}

struct Engine<'a, 'c> {
    prototype: &'a Prototype,
    analysis: &'a Analysis,
    context: &'c mut Context,
    function_id: usize,
    local_start: usize,
    upvalues: Vec<VariableId>,
    locals: Vec<VariableId>,
    block_start_locals: usize,
    block_end: usize,
    pending: BTreeMap<u16, Pending>,
    statements: Block,
    tables: BTreeMap<u16, TableInfo>,
    declarations: Vec<(VariableId, usize)>,
    loop_exit: Option<usize>,
    iterator_call: Option<(u16, Expr)>,
    value_mode: bool,
    value_target: Option<u16>,
}

#[derive(Clone)]
struct RecoveryState {
    context: Context,
    locals: Vec<VariableId>,
    pending: BTreeMap<u16, Pending>,
    statements: Block,
    tables: BTreeMap<u16, TableInfo>,
    declarations: Vec<(VariableId, usize)>,
    iterator_call: Option<(u16, Expr)>,
    value_mode: bool,
    value_target: Option<u16>,
}

#[derive(Clone)]
struct ConditionNode {
    start: usize,
    fall: usize,
    jump: usize,
    fall_expr: Expr,
    jump_expr: Expr,
    value: Option<Expr>,
}

const VALUE_TRUE: usize = usize::MAX;
const VALUE_FALSE: usize = usize::MAX - 1;

impl Engine<'_, '_> {
    fn condition_target(&mut self, end: usize, target: usize) -> Result<usize> {
        if target != end && self.jump_chain_contains(end, target)? {
            return Ok(end);
        }
        if target > end
            && end > 0
            && self.is_loop_exit(end - 1)?
            && self.loop_exit.is_some_and(|exit| exit == target)
        {
            return Ok(end - 1);
        }
        Ok(target)
    }
    fn save(&mut self) -> Result<RecoveryState> {
        self.charge(
            self.context.variables.len()
                + self.statements.len()
                + self.pending.len()
                + self.context.constraints.len()
                + 1,
        )?;
        Ok(RecoveryState {
            context: self.context.clone(),
            locals: self.locals.clone(),
            pending: self.pending.clone(),
            statements: self.statements.clone(),
            tables: self.tables.clone(),
            declarations: self.declarations.clone(),
            iterator_call: self.iterator_call.clone(),
            value_mode: self.value_mode,
            value_target: self.value_target,
        })
    }

    fn restore(&mut self, state: RecoveryState) {
        let work = self.context.work;
        *self.context = state.context;
        self.context.work = work;
        self.locals = state.locals;
        self.pending = state.pending;
        self.statements = state.statements;
        self.tables = state.tables;
        self.declarations = state.declarations;
        self.iterator_call = state.iterator_call;
        self.value_mode = state.value_mode;
        self.value_target = state.value_target;
    }

    fn reduce_conditions(
        &mut self,
        mut nodes: Vec<ConditionNode>,
    ) -> Result<Option<ConditionNode>> {
        while nodes.len() > 1 {
            let mut merged = false;
            for k in 0..nodes.len() - 1 {
                self.charge(1)?;
                let a = &nodes[k];
                let b = &nodes[k + 1];
                if a.value.is_some() || a.fall != b.start {
                    continue;
                }
                if let Some(value) = &b.value {
                    let value = if a.jump == VALUE_FALSE {
                        Expr::Binary(
                            Binary::And,
                            Box::new(a.fall_expr.clone()),
                            Box::new(value.clone()),
                        )
                    } else if a.jump == VALUE_TRUE {
                        Expr::Binary(
                            Binary::Or,
                            Box::new(a.jump_expr.clone()),
                            Box::new(value.clone()),
                        )
                    } else {
                        continue;
                    };
                    expression_depth(&value, 0)?;
                    nodes[k] = ConditionNode {
                        start: a.start,
                        fall: b.fall,
                        jump: b.jump,
                        fall_expr: Expr::Bool(false),
                        jump_expr: Expr::Bool(true),
                        value: Some(value),
                    };
                    nodes.remove(k + 1);
                    merged = true;
                    break;
                }
                let (fall_expr, jump_expr) = if a.jump == b.jump {
                    (
                        Expr::Binary(
                            Binary::And,
                            Box::new(a.fall_expr.clone()),
                            Box::new(b.fall_expr.clone()),
                        ),
                        Expr::Binary(
                            Binary::Or,
                            Box::new(a.jump_expr.clone()),
                            Box::new(b.jump_expr.clone()),
                        ),
                    )
                } else if a.jump == b.fall {
                    (
                        Expr::Binary(
                            Binary::Or,
                            Box::new(a.jump_expr.clone()),
                            Box::new(b.fall_expr.clone()),
                        ),
                        Expr::Binary(
                            Binary::And,
                            Box::new(a.fall_expr.clone()),
                            Box::new(b.jump_expr.clone()),
                        ),
                    )
                } else {
                    continue;
                };
                expression_depth(&fall_expr, 0)?;
                expression_depth(&jump_expr, 0)?;
                nodes[k] = ConditionNode {
                    start: a.start,
                    fall: b.fall,
                    jump: b.jump,
                    fall_expr,
                    jump_expr,
                    value: None,
                };
                nodes.remove(k + 1);
                merged = true;
                break;
            }
            if !merged {
                return Ok(None);
            }
        }
        Ok(nodes.pop())
    }
    fn block(&mut self, mut pc: usize, end: usize, depth: usize) -> Result<()> {
        if depth >= MAX_DEPTH {
            return Err(Error::new("control-flow nesting limit exceeded"));
        }
        while pc < end {
            self.charge(self.analysis.predecessors[pc].len() + 1)?;
            // A break from a nested loop may be threaded through this while's
            // closing jump. It is another edge to the active header, not a
            // second loop beginning at the same instruction.
            let active_while = self.loop_exit == Some(self.block_end)
                && self.block_end > 1
                && !self.analysis.code[self.block_end - 2].is_test()
                && self.jump_target(self.block_end - 1).ok() == Some(pc);
            let back = self.analysis.predecessors[pc]
                .iter()
                .copied()
                .filter(|&q| {
                    !active_while && q >= pc && q < end && self.jump_target(q).ok() == Some(pc)
                })
                .max();
            if let Some(back) = back {
                pc = self.backward_loop(pc, back, depth).map_err(|err| {
                    Error::new(format!("{} instruction {pc}: {err}", self.analysis.path))
                })?;
                continue;
            }
            // A break closes captured locals through the enclosing loop scope.
            if self.analysis.code[pc].op == Op::Close && self.is_loop_exit(pc + 1)? {
                self.charge(1)?;
                self.promote_all()?;
                pc += 1;
                continue;
            }
            let value_end =
                if self.analysis.code[pc].is_test() || self.analysis.code[pc].op == Op::Jump {
                    self.try_value(pc, end)?
                } else {
                    None
                };
            let stores = if value_end.is_none() {
                self.store_group(pc, end)?
            } else {
                None
            };
            let next = if let Some(after) = value_end.or(stores) {
                Ok(after)
            } else if self.analysis.code[pc].op == Op::Jump && self.generic_target(pc).is_some() {
                self.generic_for(pc, end, depth)
            } else if self.analysis.code[pc].op == Op::ForPrep {
                self.numeric_for(pc, end, depth)
            } else if self.analysis.code[pc].op == Op::Jump && self.is_loop_exit(pc)? {
                self.promote_all()?;
                self.statements.push(Statement::Break);
                Ok(pc + 1)
            } else if matches!(
                self.analysis.code[pc].op,
                Op::Test | Op::Eq | Op::Lt | Op::Le | Op::Jump
            ) {
                self.conditional(pc, end, depth)
            } else {
                self.exec(pc)
            };
            pc = next.map_err(|err| {
                Error::new(format!("{} instruction {pc}: {err}", self.analysis.path))
            })?;
            if pc > end {
                return Err(Error::new("instruction crosses structured block boundary"));
            }
        }
        Ok(())
    }

    fn branch(&mut self, start: usize, end: usize, depth: usize) -> Result<Block> {
        let mut child = Engine {
            prototype: self.prototype,
            analysis: self.analysis,
            context: self.context,
            function_id: self.function_id,
            local_start: self.local_start,
            upvalues: self.upvalues.clone(),
            locals: self.locals.clone(),
            block_start_locals: self.locals.len(),
            block_end: end,
            pending: BTreeMap::new(),
            statements: vec![],
            tables: BTreeMap::new(),
            declarations: vec![],
            loop_exit: self.loop_exit,
            iterator_call: None,
            value_mode: false,
            value_target: None,
        };
        child.block(start, end, depth + 1)?;
        child.promote_all()?;
        Ok(child.statements)
    }

    fn store_group(&mut self, pc: usize, end: usize) -> Result<Option<usize>> {
        // A constant last RHS can be encoded directly in a table store. Earlier
        // values occupy descending temporary registers; LHS addresses precede
        // them and must be evaluated in the original left-to-right order.
        let source = |i: Instruction| match i.op {
            Op::Move if usize::from(i.a) < self.locals.len() => Some(Some(i.b)),
            Op::SetGlobal | Op::SetUpvalue => Some(Some(i.a)),
            Op::SetField | Op::SetTable if !self.tables.contains_key(&i.a) => {
                Some((i.c < 256).then_some(i.c))
            }
            _ => None,
        };
        let mut high = None;
        let mut registers = 0;
        let mut stores = vec![];
        let mut cursor = pc;
        while cursor < end {
            let instruction = self.analysis.code[cursor];
            let Some(value) = source(instruction) else {
                break;
            };
            if let Some(register) = value {
                if high.is_some_and(|high| usize::from(register) + registers != usize::from(high))
                    || !self.pending.get(&register).is_some_and(|p| {
                        !p.open && p.method.is_none() && !matches!(p.expression, Expr::Function(_))
                    })
                {
                    break;
                }
                high.get_or_insert(register);
                registers += 1;
            } else if high.is_some() {
                break;
            }
            stores.push((instruction, value));
            cursor = self.analysis.next(cursor);
        }
        self.charge(stores.len() + 1)?;
        let Some(high) = high else {
            return Ok(None);
        };
        let mut last = high;
        while let Some(pending) = self.pending.get(&(last + 1)) {
            if pending.open || self.analysis.use_count(pending.start, last + 1) != 0 {
                break;
            }
            last += 1;
        }
        if stores.len() < 2 && last == high {
            return Ok(None);
        }
        let mut values = vec![];
        for &(store, register) in stores.iter().rev() {
            values.push(if let Some(register) = register {
                self.take(register)?.truncated()
            } else {
                self.constant(u32::from(store.c - 256))?
            });
        }
        if last == high && stores[0].1.is_some() {
            while values.len() > 1 && values.last() == Some(&Expr::Nil) {
                values.pop();
            }
        }
        for register in high + 1..=last {
            values.push(self.take(register)?.truncated());
        }
        let mut targets = vec![];
        for (store, _) in stores.into_iter().rev() {
            targets.push(match store.op {
                Op::Move => Expr::Local(self.locals[usize::from(store.a)]),
                Op::SetGlobal => Expr::Global(self.name(store.bx)?),
                Op::SetUpvalue => Expr::Upvalue(self.upvalues[usize::from(store.b)]),
                Op::SetField | Op::SetTable => {
                    let key = if store.op == Op::SetField {
                        self.constant(u32::from(store.b))?
                    } else {
                        self.rk(store.b)?.expression
                    };
                    let object = self.take(store.a)?.expression;
                    Expr::Index(Box::new(object), Box::new(key))
                }
                _ => unreachable!(),
            });
        }
        self.statement(Statement::Assign { targets, values })?;
        Ok(Some(cursor))
    }

    fn backward_loop(&mut self, header: usize, back: usize, depth: usize) -> Result<usize> {
        self.promote_all()?;
        let repeat = back > header && self.analysis.code[back - 1].is_test();
        let mut child = Engine {
            prototype: self.prototype,
            analysis: self.analysis,
            context: self.context,
            function_id: self.function_id,
            local_start: self.local_start,
            upvalues: self.upvalues.clone(),
            locals: self.locals.clone(),
            block_start_locals: self.locals.len(),
            block_end: back + 1,
            pending: BTreeMap::new(),
            statements: vec![],
            tables: BTreeMap::new(),
            declarations: vec![],
            loop_exit: Some(back + 1),
            iterator_call: None,
            value_mode: false,
            value_target: None,
        };
        if repeat {
            let mut tests = vec![back - 1];
            for candidate in header..back - 1 {
                child.charge(1)?;
                if !child.analysis.code[candidate].is_test() {
                    continue;
                }
                let mut chain = vec![candidate];
                let mut cursor = candidate + 2;
                while cursor < back {
                    let Some(test) = child.condition_test(cursor, back)? else {
                        break;
                    };
                    if (cursor..test).any(|q| {
                        child.analysis.writes[q]
                            .iter()
                            .any(|&r| usize::from(r) < child.block_start_locals)
                    }) {
                        break;
                    }
                    chain.push(test);
                    cursor = test + 2;
                }
                if cursor == back + 1 {
                    let mut nodes = vec![];
                    for &test in &chain {
                        let target = child.jump_target(test + 1)?;
                        nodes.push(ConditionNode {
                            start: test,
                            fall: if test + 2 == back + 1 {
                                VALUE_TRUE
                            } else {
                                test + 2
                            },
                            jump: if target == header {
                                VALUE_FALSE
                            } else if target == back + 1 {
                                VALUE_TRUE
                            } else {
                                target
                            },
                            fall_expr: Expr::Bool(true),
                            jump_expr: Expr::Bool(false),
                            value: None,
                        });
                    }
                    // Include expression producers in the following atom's
                    // entry, matching the preceding test's fallthrough.
                    for k in 1..nodes.len() {
                        nodes[k].start = chain[k - 1] + 2;
                    }
                    if child
                        .reduce_conditions(nodes)?
                        .is_some_and(|n| n.fall == VALUE_TRUE && n.jump == VALUE_FALSE)
                    {
                        tests = chain;
                        break;
                    }
                }
            }
            let mut cursor = header;
            let mut nodes = vec![];
            let first_test = tests[0];
            for test in tests {
                if cursor > first_test {
                    for q in cursor..test {
                        child.charge(1)?;
                        child.charge(first_test - header)?;
                        if let Some(&register) = child.analysis.writes[q].iter().min()
                            && usize::from(register) >= child.block_start_locals
                            && let Some(definition) = (header..first_test)
                                .rev()
                                .find(|&p| child.analysis.writes[p].contains(&register))
                            && child.analysis.use_count(definition, register) == 0
                        {
                            if child.pending.contains_key(&register) {
                                child.promote(register)?;
                            }
                            if let Some(index) = child
                                .declarations
                                .iter()
                                .filter(|(id, _)| child.context.variables[*id].register >= register)
                                .map(|(_, at)| *at)
                                .min()
                            {
                                let body = child.statements.split_off(index);
                                child.statements.push(Statement::Do(body));
                                child.locals.truncate(usize::from(register));
                                child.declarations.retain(|(id, at)| {
                                    child.context.variables[*id].register < register && *at < index
                                });
                            }
                        }
                    }
                }
                child.block(cursor, test, depth + 1)?;
                let right = child.condition_expr(test)?;
                let target = child.jump_target(test + 1)?;
                nodes.push(ConditionNode {
                    start: cursor,
                    fall: if test + 2 == back + 1 {
                        VALUE_TRUE
                    } else {
                        test + 2
                    },
                    jump: if target == header {
                        VALUE_FALSE
                    } else if target == back + 1 {
                        VALUE_TRUE
                    } else {
                        target
                    },
                    jump_expr: negate(right.clone()),
                    fall_expr: right,
                    value: None,
                });
                cursor = test + 2;
            }
            child.promote_all()?;
            let condition = child
                .reduce_conditions(nodes)?
                .ok_or_else(|| Error::new("irreducible repeat condition"))?
                .fall_expr;
            self.statements.push(Statement::Repeat {
                body: child.statements,
                condition,
            });
        } else {
            // Reduce the same Boolean decision graph used by statement
            // conditions. OR edges may jump into the body rather than to the
            // loop exit, so the first atom alone cannot identify a while.
            let initial = child.save()?;
            let test = child.condition_test(header, back)?.unwrap_or(back);
            let candidate = if test < back {
                child.block(header, test, depth + 1)?;
                Some(child.statement_condition(test, back + 1)?)
            } else {
                None
            };
            let (condition, body_start) = if let Some((condition, body_start, exit)) = candidate
                && child.jump_chain_contains(back + 1, exit)?
                && child.statements.is_empty()
                && child.pending.is_empty()
            {
                (condition, body_start)
            } else {
                child.restore(initial);
                (Expr::Bool(true), header)
            };
            child.block(body_start, back, depth + 1)?;
            child.promote_all()?;
            self.statements.push(Statement::While {
                condition,
                body: child.statements,
            });
        }
        Ok(back + 1)
    }

    fn condition_test(&mut self, start: usize, end: usize) -> Result<Option<usize>> {
        let mut test = start;
        while test < end && !self.analysis.code[test].is_test() {
            self.charge(1)?;
            let i = self.analysis.code[test];
            if matches!(
                i.op,
                Op::Jump
                    | Op::Return
                    | Op::TailCall
                    | Op::Close
                    | Op::ForPrep
                    | Op::ForLoop
                    | Op::TForLoop
                    | Op::SetGlobal
                    | Op::SetUpvalue
                    | Op::SetField
                    | Op::SetTable
                    | Op::SetList
            ) || (i.op == Op::Call && i.c == 1)
                || (i.op == Op::LoadBool && i.c != 0)
            {
                return Ok(None);
            }
            test = self.analysis.next(test);
        }
        Ok((test < end).then_some(test))
    }

    fn jump_chain_contains(&mut self, mut start: usize, target: usize) -> Result<bool> {
        let mut visited = BTreeSet::new();
        while visited.insert(start) {
            self.charge(1)?;
            if start == target {
                return Ok(true);
            }
            if start > 0 && self.analysis.code[start - 1].is_test() {
                break;
            }
            match self.jump_target(start) {
                Ok(next) => start = next,
                Err(_) => break,
            }
        }
        Ok(false)
    }

    fn is_loop_exit(&mut self, pc: usize) -> Result<bool> {
        if let Some(exit) = self.loop_exit
            && let Ok(target) = self.jump_target(pc)
        {
            self.jump_chain_contains(exit, target)
        } else {
            Ok(false)
        }
    }

    fn jump_target(&self, pc: usize) -> Result<usize> {
        let i = self
            .analysis
            .code
            .get(pc)
            .ok_or_else(|| Error::new("missing condition jump"))?;
        if i.op != Op::Jump {
            return Err(Error::new("condition is not followed by JMP"));
        }
        usize::try_from(pc as i64 + 1 + i64::from(i.sbx))
            .map_err(|_| Error::new("negative jump target"))
    }

    fn numeric_for(&mut self, pc: usize, end: usize, depth: usize) -> Result<usize> {
        self.charge(1)?;
        let i = self.analysis.code[pc];
        let target = usize::try_from(pc as i64 + 1 + i64::from(i.sbx))
            .map_err(|_| Error::new("negative FORPREP target"))?;
        let closing = self
            .analysis
            .code
            .get(target)
            .ok_or_else(|| Error::new("FORPREP target outside function"))?;
        if target <= pc
            || target >= end
            || closing.op != Op::ForLoop
            || closing.a != i.a
            || target as i64 + 1 + i64::from(closing.sbx) != pc as i64 + 1
        {
            return Err(Error::new("FORPREP has no matching FORLOOP in block"));
        }
        let tables: Vec<_> = self.tables.keys().copied().collect();
        for r in tables {
            self.close_table(r, true)?;
        }
        if i.a > 0 {
            self.promote(i.a - 1)?;
        }
        let step = self.take(i.a + 2)?.expression;
        let limit = self.take(i.a + 1)?.expression;
        let initial = self.take(i.a)?.expression;
        self.promote_all()?;
        if self.locals.len() != usize::from(i.a) {
            return Err(Error::new("numeric for base does not follow active locals"));
        }
        let mut locals = self.locals.clone();
        for r in i.a..i.a + 4 {
            let id = self.new_variable(format!("f{}_for{r}", self.function_id), r, false)?;
            locals.push(id);
        }
        let variable = locals[usize::from(i.a) + 3];
        let mut child = Engine {
            prototype: self.prototype,
            analysis: self.analysis,
            context: self.context,
            function_id: self.function_id,
            local_start: self.local_start,
            upvalues: self.upvalues.clone(),
            block_start_locals: locals.len(),
            block_end: target,
            locals,
            pending: BTreeMap::new(),
            statements: vec![],
            tables: BTreeMap::new(),
            declarations: vec![],
            loop_exit: Some(target + 1),
            iterator_call: None,
            value_mode: false,
            value_target: None,
        };
        // The loop variable's CLOSE is emitted by the for scope itself.
        // Inner captured locals still go through ordinary scope recovery.
        let body_end = if self.analysis.code[target - 1].op == Op::Close
            && self.analysis.code[target - 1].a == i.a + 3
        {
            target - 1
        } else {
            target
        };
        child.block(pc + 1, body_end, depth + 1)?;
        child.promote_all()?;
        let body = child.statements;
        let step = if step == Expr::Number(1f32.to_bits()) {
            None
        } else {
            Some(step)
        };
        self.statements.push(Statement::NumericFor {
            variable,
            initial,
            limit,
            step,
            body,
        });
        Ok(target + 1)
    }

    fn generic_target(&self, pc: usize) -> Option<usize> {
        let target = self.jump_target(pc).ok()?;
        (target > pc
            && self.analysis.code.get(target)?.op == Op::TForLoop
            && self.jump_target(target + 1).ok()? == pc + 1)
            .then_some(target)
    }

    fn generic_for(&mut self, pc: usize, end: usize, depth: usize) -> Result<usize> {
        self.charge(1)?;
        let target = self
            .generic_target(pc)
            .ok_or_else(|| Error::new("invalid iterator loop"))?;
        if target + 2 > end {
            return Err(Error::new("iterator loop leaves block"));
        }
        let i = self.analysis.code[target];
        if i.c == 0 {
            return Err(Error::new("iterator loop has no variables"));
        }
        let tables: Vec<_> = self.tables.keys().copied().collect();
        for r in tables {
            self.close_table(r, true)?;
        }
        if i.a > 0 {
            self.promote(i.a - 1)?;
        }
        let mut values = vec![];
        let last = if let Some((base, call)) = self.iterator_call.take() {
            if base < i.a || base > i.a + 2 {
                return Err(Error::new("iterator call register mismatch"));
            }
            values.push(call);
            base
        } else {
            i.a + 3
        };
        for r in (i.a..last).rev() {
            let value = self.take(r)?;
            values.push(if r == i.a + 2 {
                value.truncated()
            } else {
                value.expression
            });
        }
        values.reverse();
        self.promote_all()?;
        if self.locals.len() != usize::from(i.a) {
            return Err(Error::new("iterator base does not follow active locals"));
        }
        let mut locals = self.locals.clone();
        for r in i.a..i.a + 3 + i.c {
            let id = self.new_variable(format!("f{}_for{r}", self.function_id), r, false)?;
            locals.push(id);
        }
        let variables = locals[usize::from(i.a) + 3..].to_vec();
        let mut child = Engine {
            prototype: self.prototype,
            analysis: self.analysis,
            context: self.context,
            function_id: self.function_id,
            local_start: self.local_start,
            upvalues: self.upvalues.clone(),
            block_start_locals: locals.len(),
            block_end: target,
            locals,
            pending: BTreeMap::new(),
            statements: vec![],
            tables: BTreeMap::new(),
            declarations: vec![],
            loop_exit: Some(target + 2),
            iterator_call: None,
            value_mode: false,
            value_target: None,
        };
        let body_end = if self.analysis.code[target - 1].op == Op::Close
            && self.analysis.code[target - 1].a == i.a + 3
        {
            target - 1
        } else {
            target
        };
        child.block(pc + 1, body_end, depth + 1)?;
        child.promote_all()?;
        self.statements.push(Statement::GenericFor {
            variables,
            values,
            body: child.statements,
        });
        Ok(target + 2)
    }

    fn conditional(&mut self, pc: usize, end: usize, depth: usize) -> Result<usize> {
        self.charge(1)?;
        let width = if self.analysis.code[pc].op == Op::Jump {
            1
        } else {
            2
        };
        let target = self.jump_target(pc + width - 1)?;
        let false_start = self.condition_target(end, target)?;
        // Comparisons used as values end in a false/true LOADBOOL pair.
        // The test's jump selects true; condition_expr describes fallthrough.
        if pc + 4 <= end && false_start == pc + 3 {
            let no = self.analysis.code[pc + 2];
            let yes = self.analysis.code[pc + 3];
            if no.op == Op::LoadBool
                && no.b == 0
                && no.c == 1
                && yes.op == Op::LoadBool
                && yes.b == 1
                && yes.c == 0
                && no.a == yes.a
            {
                let expression = negate(self.condition_expr(pc)?);
                self.push(no.a, expression, pc + 3, pc, false, false)?;
                return Ok(pc + 4);
            }
        }
        if false_start < pc + width || false_start > end {
            if let Some(next) = self.break_condition(pc, end)? {
                return Ok(next);
            }
            return Err(Error::new("non-forward conditional is not implemented"));
        }
        self.prepare(pc, None)?;
        let reads = &self.analysis.reads[pc];
        let unrelated: Vec<_> = self
            .pending
            .keys()
            .copied()
            .filter(|r| !reads.contains(r))
            .collect();
        for r in unrelated {
            self.promote(r)?;
        }
        // Branch temporaries begin above locals that survive the test, even
        // when those locals have no later reads.
        let first = self
            .first_write(pc + width)?
            .into_iter()
            .chain(self.first_write(false_start)?)
            .max();
        if let Some(first) = first {
            let locals: Vec<_> = self
                .pending
                .keys()
                .copied()
                .filter(|&r| r < first)
                .collect();
            for r in locals {
                self.promote(r)?;
            }
        }
        let (condition, then_start, mut false_start) = self.statement_condition(pc, end)?;
        self.promote_all()?;
        if self.analysis.code[pc].op == Op::Jump {
            // Consecutive constant-false blocks can share their final jump
            // target after threading. Their physical jump headers still mark
            // separate local scopes, including unreachable captured locals.
            for next in then_start..false_start {
                self.charge(1)?;
                if self.analysis.code[next].op == Op::Jump
                    && (next == 0 || !self.analysis.code[next - 1].is_test())
                    && self.jump_target(next)? == false_start
                {
                    false_start = next;
                    break;
                }
            }
        }
        // A false exit may be threaded through an `else break` jump. The
        // preceding escape still marks the physical end of the then branch.
        for q in then_start..false_start.saturating_sub(1) {
            self.charge(1)?;
            if self.analysis.code[q].op == Op::Jump
                && (q == 0 || !self.analysis.code[q - 1].is_test())
                && self.analysis.code[q + 1].op == Op::Jump
                && self.is_loop_exit(q + 1)?
                && self.jump_target(q)? > q + 1
                && !self.jump_chain_contains(q, false_start)?
                && self.jump_chain_contains(q + 1, false_start)?
            {
                false_start = q + 1;
                break;
            }
        }
        let mut then_end = false_start;
        let mut after = false_start;
        let mut has_else = false;
        if false_start > pc + 2
            && self.analysis.code[false_start - 1].op == Op::Jump
            && !self.analysis.code[false_start - 2].is_test()
            && !self.is_loop_exit(false_start - 1)?
            && (self.jump_target(false_start - 1)? >= false_start
                || self.jump_chain_contains(end, self.jump_target(false_start - 1)?)?)
        {
            after = self.jump_target(false_start - 1)?;
            if (after < false_start || after > end) && self.jump_chain_contains(end, after)? {
                after = end;
            }
            if after < false_start || after > end {
                return Err(Error::new("conditional escape leaves block"));
            }
            then_end -= 1;
            has_else = true;
        }
        let then_body = self.branch(then_start, then_end, depth)?;
        let else_body = if has_else {
            Some(self.branch(false_start, after, depth)?)
        } else {
            None
        };
        self.statements.push(Statement::If {
            condition,
            then_body,
            else_body,
        });
        Ok(after)
    }

    fn break_condition(&mut self, pc: usize, end: usize) -> Result<Option<usize>> {
        let Some(exit) = self.loop_exit else {
            return Ok(None);
        };
        if !self.analysis.code[pc].is_test() || !self.is_loop_exit(pc + 1)? {
            return Ok(None);
        }
        let initial = self.save()?;
        let mut nodes = vec![];
        let mut start = pc;
        let mut candidates = vec![];
        while let Some(test) = self.condition_test(start, end)? {
            if self.analysis.code[test].op == Op::TestSet {
                break;
            }
            let mut cursor = start;
            while cursor < test {
                cursor = self.exec(cursor)?;
            }
            let fall_expr = self.condition_expr(test)?;
            if self.statements.len() != initial.statements.len() {
                break;
            }
            let target = self.jump_target(test + 1)?;
            nodes.push(ConditionNode {
                start,
                fall: test + 2,
                jump: if self.jump_chain_contains(exit, target)? {
                    VALUE_TRUE
                } else {
                    target
                },
                jump_expr: negate(fall_expr.clone()),
                fall_expr,
                value: None,
            });
            let next = test + 2;
            let explicit_break = next < end && self.is_loop_exit(next)?;
            let continuation = next + usize::from(explicit_break);
            self.charge(nodes.len())?;
            let mut graph = nodes.clone();
            for node in &mut graph {
                if node.fall == next {
                    node.fall = if explicit_break {
                        VALUE_TRUE
                    } else {
                        VALUE_FALSE
                    };
                }
                if node.jump == continuation {
                    node.jump = VALUE_FALSE;
                }
            }
            if let Some(node) = self.reduce_conditions(graph)? {
                let condition = if node.fall == VALUE_TRUE && node.jump == VALUE_FALSE {
                    Some(node.fall_expr)
                } else if node.fall == VALUE_FALSE && node.jump == VALUE_TRUE {
                    Some(node.jump_expr)
                } else {
                    None
                };
                if let Some(condition) = condition
                    && self.pending.keys().all(|r| initial.pending.contains_key(r))
                {
                    candidates.push((condition, continuation, self.save()?));
                }
            }
            if explicit_break {
                break;
            }
            start = next;
        }
        self.restore(initial);
        if let Some((condition, continuation, state)) = candidates.pop() {
            self.restore(state);
            self.promote_all()?;
            self.statements.push(Statement::If {
                condition,
                then_body: vec![Statement::Break],
                else_body: None,
            });
            Ok(Some(continuation))
        } else {
            Ok(None)
        }
    }

    fn try_value(&mut self, pc: usize, end: usize) -> Result<Option<usize>> {
        if self.context.value_depth >= MAX_DEPTH {
            return Err(Error::new("value reconstruction nesting limit exceeded"));
        }
        self.context.value_depth += 1;
        let result = self.try_value_inner(pc, end);
        self.context.value_depth -= 1;
        result
    }

    fn try_value_inner(&mut self, pc: usize, end: usize) -> Result<Option<usize>> {
        let first = self.analysis.code[pc];
        let jp = if first.op == Op::Jump { pc } else { pc + 1 };
        let mut final_pc = self.jump_target(jp)?;
        if first.op == Op::TestSet
            && final_pc == pc + 2
            && let Some(&id) = self.locals.get(usize::from(first.a))
        {
            self.prepare(pc, None)?;
            let operand = self.take(first.b)?.expression;
            let expression = Expr::Binary(
                if first.c == 0 {
                    Binary::And
                } else {
                    Binary::Or
                },
                Box::new(operand),
                Box::new(Expr::Local(id)),
            );
            self.push(first.a, expression, pc + 1, pc, false, false)?;
            return Ok(Some(pc + 2));
        }
        if final_pc <= pc + 1 || final_pc > end {
            return Ok(None);
        }
        let mut q = jp + 1;
        while q < final_pc {
            self.charge(1)?;
            let i = self.analysis.code[q];
            match i.op {
                Op::Jump => {
                    let target = self.jump_target(q)?;
                    let target = self.threaded_value_end(q, target)?;
                    if target <= q || target > end {
                        return Ok(None);
                    }
                    final_pc = final_pc.max(target);
                }
                Op::LoadBool if i.c != 0 => {
                    final_pc = final_pc.max(q + 2);
                }
                Op::ForPrep
                | Op::ForLoop
                | Op::TForLoop
                | Op::Return
                | Op::TailCall
                | Op::Close => return Ok(None),
                _ => {}
            }
            q = self.analysis.next(q);
        }
        if final_pc > end || final_pc < pc + 3 {
            return Ok(None);
        }
        let no = self.analysis.code[final_pc - 2];
        let yes = self.analysis.code[final_pc - 1];
        let labels = no.op == Op::LoadBool
            && no.b == 0
            && no.c == 1
            && yes.op == Op::LoadBool
            && yes.b == 1
            && yes.c == 0
            && no.a == yes.a;
        let (register, leaf_end) = if labels {
            (yes.a, final_pc - 2)
        } else {
            let writes = &self.analysis.writes[final_pc - 1];
            let last = self.analysis.code[final_pc - 1];
            if matches!(last.op, Op::SetList | Op::SetField | Op::SetTable)
                && self.analysis.code[pc..final_pc]
                    .iter()
                    .any(|i| i.op == Op::NewTable && i.a == last.a)
            {
                (last.a, final_pc)
            } else if writes.len() != 1 {
                return Ok(None);
            } else {
                (*writes.first().unwrap(), final_pc)
            }
        };
        if (first.op == Op::TestSet && first.a != register)
            || (usize::from(register) < self.locals.len()
                && !labels
                && first.op != Op::TestSet
                && !(first.op == Op::Test
                    && first.a == register
                    && self.jump_target(jp)? == final_pc
                    && self
                        .analysis
                        .code
                        .get(final_pc)
                        .is_some_and(|i| i.op == Op::Jump))
                && !self.analysis.code[pc..leaf_end]
                    .iter()
                    .any(|i| i.op == Op::TestSet && i.a == register))
        {
            return Ok(None);
        }
        if first.op == Op::TestSet
            && first.b + 1 == register
            && let (Some(prefix), Some(excess)) =
                (self.pending.get(&first.b), self.pending.get(&register))
            && excess.uses == 0
            && prefix.statement == excess.statement
            && !matches!(prefix.expression, Expr::Function(_))
        {
            let excess = self.pending.remove(&register).unwrap();
            self.promote(first.b)?;
            if let Some(Statement::Local { values, .. }) = self.statements.last_mut() {
                values.push(excess.expression);
            } else {
                return Err(Error::new("discarded initializer has no local declaration"));
            }
        }
        if let Some(previous) = self.pending.get(&register)
            && self.analysis.code[pc..leaf_end]
                .iter()
                .any(|i| i.op == Op::TestSet && i.a == register)
        {
            let start = previous.start;
            let top = self
                .pending
                .iter()
                .filter(|(_, p)| p.start <= start)
                .map(|(&r, _)| r)
                .max()
                .unwrap();
            self.promote(top)?;
        }
        if first.op == Op::TestSet
            && usize::from(register) < self.locals.len()
            && let Some((&top, _)) = self.pending.range(..first.b).next_back()
        {
            self.promote(top)?;
        }
        if labels
            && matches!(first.op, Op::Eq | Op::Lt | Op::Le)
            && let Some(top) = self.analysis.reads[pc]
                .iter()
                .copied()
                .filter(|r| self.pending.get(r).is_some_and(|p| p.uses > 1))
                .max()
        {
            self.promote(top)?;
        }
        {
            let certain = labels || first.op == Op::TestSet;
            let mut below: BTreeSet<_> = self.pending.range(..register).map(|(&r, _)| r).collect();
            let mut top = None;
            for q in pc..leaf_end {
                self.charge(1)?;
                for &r in &self.analysis.reads[q] {
                    if (certain || q != pc) && below.contains(&r) {
                        top = Some(top.map_or(r, |old: u16| old.max(r)));
                    }
                }
                for r in &self.analysis.writes[q] {
                    below.remove(r);
                }
            }
            if !certain
                && top.is_some_and(|top| {
                    self.analysis.reads[pc]
                        .iter()
                        .any(|r| self.pending.contains_key(r) && *r <= top)
                })
            {
                top = None;
            }
            if let Some(top) = top {
                self.promote(top)?;
            }
        }
        let initial = self.save()?;
        self.value_mode = true;
        self.value_target = Some(register);
        let result = self.value_region(pc, final_pc, leaf_end, register, labels);
        self.value_mode = initial.value_mode;
        self.value_target = initial.value_target;
        match result {
            Ok(expression) if self.statements.len() == initial.statements.len() => {
                self.push(register, expression, final_pc - 1, pc, false, false)?;
                Ok(Some(final_pc))
            }
            _ => {
                self.restore(initial);
                Ok(None)
            }
        }
    }

    fn value_region(
        &mut self,
        pc: usize,
        final_pc: usize,
        leaf_end: usize,
        register: u16,
        labels: bool,
    ) -> Result<Expr> {
        let mut nodes = vec![];
        let mut start = pc;
        while start < leaf_end {
            let mut q = start;
            loop {
                self.charge(1)?;
                if q == leaf_end {
                    let value = self
                        .pending
                        .remove(&register)
                        .ok_or_else(|| Error::new("value leaf without pending result"))?
                        .expression;
                    if self.pending.keys().any(|&r| r > register) {
                        return Err(Error::new("value leaves temporaries"));
                    }
                    nodes.push(ConditionNode {
                        start,
                        fall: VALUE_FALSE,
                        jump: VALUE_TRUE,
                        fall_expr: Expr::Bool(false),
                        jump_expr: Expr::Bool(true),
                        value: Some(value),
                    });
                    start = q;
                    break;
                }
                let i = self.analysis.code[q];
                if q > pc
                    && i.is_test()
                    && self.tables.contains_key(&register)
                    && let Some(next) = self.try_value(q, leaf_end)?
                {
                    q = next;
                    continue;
                }
                if i.op == Op::Jump && q == start {
                    let target = self.jump_target(q)?;
                    let jump = if labels && target == final_pc - 1 {
                        VALUE_TRUE
                    } else if labels && target == final_pc - 2 {
                        VALUE_FALSE
                    } else if target > q && target < leaf_end {
                        target
                    } else {
                        return Err(Error::new("constant jump outside value labels"));
                    };
                    nodes.push(ConditionNode {
                        start,
                        fall: q + 1,
                        jump,
                        fall_expr: Expr::Bool(false),
                        jump_expr: Expr::Bool(true),
                        value: None,
                    });
                    start = q + 1;
                    break;
                }
                if i.op == Op::Jump
                    && labels
                    && q + 1 == leaf_end
                    && self.jump_chain_contains(final_pc, self.jump_target(q)?)?
                {
                    q = leaf_end;
                    continue;
                }
                if i.is_test() {
                    let mut fall_expr = if i.op == Op::TestSet {
                        self.prepare(q, None)?;
                        let expression = self.take(i.b)?.expression;
                        if i.c == 0 {
                            expression
                        } else {
                            negate(expression)
                        }
                    } else {
                        self.condition_expr(q)?
                    };
                    let mut jump_expr = negate(fall_expr.clone());
                    let target = self.jump_target(q + 1)?;
                    let jump = if target == final_pc {
                        if !matches!(i.op, Op::Test | Op::TestSet) || i.a != register {
                            return Err(Error::new("value jump without result"));
                        }
                        // Keep the tested operand, including its falsy value.
                        if i.c != 0 {
                            jump_expr = negate(fall_expr.clone());
                            fall_expr = negate(jump_expr.clone());
                            VALUE_TRUE
                        } else {
                            VALUE_FALSE
                        }
                    } else if labels && target == final_pc - 1 {
                        VALUE_TRUE
                    } else if labels && target == final_pc - 2 {
                        VALUE_FALSE
                    } else if target > q + 1 && target < leaf_end {
                        target
                    } else {
                        return Err(Error::new("jump outside value"));
                    };
                    nodes.push(ConditionNode {
                        start,
                        fall: if q + 2 == leaf_end && labels {
                            VALUE_FALSE
                        } else {
                            q + 2
                        },
                        jump,
                        fall_expr,
                        jump_expr,
                        value: None,
                    });
                    start = q + 2;
                    break;
                }
                if matches!(
                    i.op,
                    Op::Jump
                        | Op::Return
                        | Op::TailCall
                        | Op::Close
                        | Op::ForPrep
                        | Op::ForLoop
                        | Op::TForLoop
                        | Op::SetGlobal
                        | Op::SetUpvalue
                        | Op::SetField
                        | Op::SetTable
                        | Op::SetList
                ) && !(matches!(i.op, Op::SetList | Op::SetField | Op::SetTable)
                    && self.tables.contains_key(&i.a))
                    || (i.op == Op::Call && i.c == 1)
                    || (i.op == Op::LoadBool && i.c != 0)
                {
                    return Err(Error::new("statement in value"));
                }
                if q == start
                    && start != pc
                    && usize::from(register) >= self.locals.len()
                    && self.analysis.writes[q]
                        .iter()
                        .min()
                        .is_some_and(|&r| r != register)
                {
                    return Err(Error::new("value operand starts above result register"));
                }
                q = self.exec(q)?;
                if q > leaf_end {
                    return Err(Error::new("value operand crosses boundary"));
                }
            }
        }
        let node = self
            .reduce_conditions(nodes)?
            .ok_or_else(|| Error::new("irreducible value"))?;
        if let Some(value) = node.value {
            Ok(value)
        } else if node.fall == VALUE_FALSE && node.jump == VALUE_TRUE {
            Ok(node.jump_expr)
        } else {
            Err(Error::new("value does not produce a result"))
        }
    }

    fn threaded_value_end(&mut self, pc: usize, target: usize) -> Result<usize> {
        for end in pc + 3..target.min(self.analysis.code.len()) {
            self.charge(1)?;
            let no = self.analysis.code[end - 2];
            let yes = self.analysis.code[end - 1];
            if no.op == Op::LoadBool
                && no.b == 0
                && no.c == 1
                && yes.op == Op::LoadBool
                && yes.b == 1
                && yes.c == 0
                && no.a == yes.a
                && self.analysis.code[end].op == Op::Jump
                && self.jump_chain_contains(end, target)?
            {
                return Ok(end);
            }
        }
        Ok(target)
    }

    fn statement_condition(&mut self, pc: usize, end: usize) -> Result<(Expr, usize, usize)> {
        let initial = self.save()?;
        let mut nodes = vec![];
        let mut states = vec![];
        let mut start = pc;
        while start < end {
            if start == pc && self.analysis.code[start].op == Op::Jump {
                let target = self.jump_target(start)?;
                nodes.push(ConditionNode {
                    start,
                    fall: start + 1,
                    jump: self.condition_target(end, target)?,
                    fall_expr: Expr::Bool(false),
                    jump_expr: Expr::Bool(true),
                    value: None,
                });
                states.push(self.save()?);
                start += 1;
                continue;
            }
            if start != pc
                && self.analysis.predecessors[start]
                    .iter()
                    .any(|&q| q >= start)
            {
                break;
            }
            let Some(test) = self.condition_test(start, end)? else {
                break;
            };
            if self.analysis.code[test].op == Op::TestSet || test + 1 >= end {
                break;
            }
            let result = (|| -> Result<()> {
                let mut q = start;
                while q < test {
                    q = self.exec(q)?;
                }
                let fall_expr = self.condition_expr(test)?;
                if self.statements.len() != initial.statements.len() {
                    return Err(Error::new("statement in condition"));
                }
                let target = self.jump_target(test + 1)?;
                let jump = self.condition_target(end, target)?;
                nodes.push(ConditionNode {
                    start,
                    fall: test + 2,
                    jump,
                    jump_expr: negate(fall_expr.clone()),
                    fall_expr,
                    value: None,
                });
                states.push(self.save()?);
                Ok(())
            })();
            if result.is_err() {
                break;
            }
            start = test + 2;
        }
        self.restore(initial.clone());
        for count in (1..=nodes.len()).rev() {
            let then_start = nodes[count - 1].fall;
            let starts: BTreeSet<_> = nodes[1..count].iter().map(|n| n.start).collect();
            let exits: BTreeSet<_> = nodes[..count]
                .iter()
                .map(|n| n.jump)
                .filter(|j| *j != then_start && !starts.contains(j))
                .collect();
            if exits.len() > 1 {
                continue;
            }
            let false_start = exits.first().copied().unwrap_or(then_start);
            if false_start < then_start || false_start > end {
                continue;
            }
            if count > 1
                && false_start != then_start
                && let Some(first) = self.first_write(then_start)?
                && usize::from(first) > initial.locals.len()
            {
                let mut local_condition = false;
                for node in &nodes[1..count] {
                    for q in node.start..node.fall - 2 {
                        self.charge(1)?;
                        if self.analysis.code[q].op != Op::Data
                            && self.analysis.writes[q]
                                .iter()
                                .any(|&r| usize::from(r) >= initial.locals.len() && r < first)
                        {
                            local_condition = true;
                        }
                    }
                }
                if local_condition {
                    continue;
                }
            }
            if let Some(node) = self.reduce_conditions(nodes[..count].to_vec())?
                && node.fall == then_start
                && node.jump == false_start
                && states[count - 1]
                    .pending
                    .keys()
                    .all(|r| initial.pending.contains_key(r))
            {
                self.restore(states.swap_remove(count - 1));
                return Ok((node.fall_expr, then_start, false_start));
            }
        }
        self.restore(initial);
        let target = self.jump_target(pc + 1)?;
        let target = self.condition_target(end, target)?;
        Ok((self.condition_expr(pc)?, pc + 2, target))
    }

    fn condition_expr(&mut self, pc: usize) -> Result<Expr> {
        self.prepare(pc, None)?;
        let i = self.analysis.code[pc];
        Ok(if i.op == Op::Test {
            let value = self.take(i.a)?.expression;
            if i.c == 0 {
                value
            } else {
                Expr::Unary(Unary::Not, Box::new(value))
            }
        } else {
            let right = self.rk(i.c)?;
            let left = self.rk(i.b)?;
            let mut constant_precedes_expression = i.b >= 256
                && right.pending.as_ref().is_some_and(|pending| {
                    self.analysis.code[pending.start..pc]
                        .iter()
                        .any(|instruction| {
                            instruction_constants(*instruction)
                                .into_iter()
                                .any(|index| index > u32::from(i.b - 256))
                        })
                });
            if constant_precedes_expression {
                let start = right.pending.as_ref().unwrap().start;
                for q in 0..start {
                    self.charge(1)?;
                    if instruction_constants(self.analysis.code[q]).contains(&u32::from(i.b - 256))
                    {
                        constant_precedes_expression = false;
                        break;
                    }
                }
            }
            let swap = i.op != Op::Eq
                && !constant_precedes_expression
                && ((i.b >= 256 && i.c < 256)
                    || (left.pending.is_some()
                        && right.pending.is_some()
                        && left.start(pc) > right.start(pc)));
            let op = match (i.op, i.a != 0) {
                (Op::Eq, false) => Binary::Eq,
                (Op::Eq, true) => Binary::Ne,
                (Op::Lt, _) => {
                    if swap {
                        Binary::Gt
                    } else {
                        Binary::Lt
                    }
                }
                (Op::Le, _) => {
                    if swap {
                        Binary::Ge
                    } else {
                        Binary::Le
                    }
                }
                _ => return Err(Error::new("unsupported condition opcode")),
            };
            let (left, right) = if swap {
                (right.expression, left.expression)
            } else {
                (left.expression, right.expression)
            };
            let comparison = Expr::Binary(op, Box::new(left), Box::new(right));
            if i.op != Op::Eq && i.a != 0 {
                Expr::Unary(Unary::Not, Box::new(comparison))
            } else {
                comparison
            }
        })
    }

    fn charge(&mut self, n: usize) -> Result<()> {
        self.context.work = self
            .context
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
    fn is_named(&self, function: &Function) -> bool {
        self.context.hashes[&function.id] != self.context.anon_hash
    }
    fn constraint(&mut self, variable: VariableId, suffix: String, target: u32) {
        self.context
            .constraints
            .entry(variable)
            .or_default()
            .push(Constraint {
                suffix,
                target,
                method_suffix: None,
            });
    }
    fn assign(&mut self, target: Expr, value: Expr) -> Result<()> {
        if let Expr::Function(function) = &value
            && self.is_named(function)
        {
            let hash = self.context.hashes[&function.id];
            let mut parts = vec![];
            let mut head = &target;
            while let Expr::Index(object, key) = head {
                let Expr::String(key) = key.as_ref() else {
                    return Err(Error::new("named function has a non-name target"));
                };
                if !super::writer::is_identifier(key) {
                    return Err(Error::new(
                        "named function target is not an identifier path",
                    ));
                }
                parts.push(String::from_utf8(key.clone()).unwrap());
                head = object;
            }
            parts.reverse();
            let (variable, name, fixed) = match head {
                Expr::Global(name) => (None, name.clone(), true),
                Expr::Local(id) | Expr::Upvalue(id) => {
                    let v = &self.context.variables[*id];
                    (Some(*id), v.name.clone(), v.fixed)
                }
                _ => {
                    return Err(Error::new(
                        "named function has no source function-statement target",
                    ));
                }
            };
            let dotted = if parts.is_empty() {
                String::new()
            } else {
                format!(".{}", parts.join("."))
            };
            let mut method = false;
            if fixed {
                if names::named_hash(&self.context.identity, &format!("{name}{dotted}")) != hash {
                    let mut method_parts = parts.clone();
                    let Some(last) = method_parts.pop() else {
                        return Err(Error::new("function hash does not match its fixed target"));
                    };
                    let suffix = format!(
                        "{}:{last}",
                        if method_parts.is_empty() {
                            String::new()
                        } else {
                            format!(".{}", method_parts.join("."))
                        }
                    );
                    if function.parameters.is_empty()
                        || names::named_hash(&self.context.identity, &format!("{name}{suffix}"))
                            != hash
                    {
                        return Err(Error::new("function hash does not match its fixed target"));
                    }
                    method = true;
                    let param = &mut self.context.variables[function.parameters[0]];
                    param.name = "self".into();
                    param.fixed = true;
                }
            } else {
                let method_suffix = if !function.parameters.is_empty() {
                    dotted
                        .rsplit_once('.')
                        .map(|(head, tail)| format!("{head}:{tail}"))
                } else {
                    None
                };
                self.context
                    .constraints
                    .entry(variable.unwrap())
                    .or_default()
                    .push(Constraint {
                        suffix: dotted,
                        target: hash,
                        method_suffix,
                    });
            }
            return self.statement(Statement::Function {
                target,
                method,
                function: function.clone(),
            });
        }
        self.statement(Statement::Assign {
            targets: vec![target],
            values: vec![value],
        })
    }
    fn local(&mut self, register: u16) -> Result<VariableId> {
        if usize::from(register) < self.local_start {
            return Err(Error::new("local declaration overlaps function parameters"));
        }
        self.new_variable(
            format!(
                "f{}_local{}",
                self.function_id,
                usize::from(register) - self.local_start
            ),
            register,
            false,
        )
    }
    fn new_variable(&mut self, mut name: String, register: u16, fixed: bool) -> Result<VariableId> {
        self.charge(1)?;
        if self.context.variables.len() >= MAX_ITEMS {
            return Err(Error::new("decompiler variable budget exceeded"));
        }
        while self.context.used_names.contains(&name) {
            self.charge(1)?;
            name.push('_');
        }
        self.context.used_names.insert(name.clone());
        let id = self.context.variables.len();
        self.context.variables.push(Variable {
            name,
            register,
            fixed,
        });
        Ok(id)
    }
    fn insert(&mut self, index: usize, statement: Statement) {
        let index = index.min(self.statements.len());
        self.statements.insert(index, statement);
        for pending in self.pending.values_mut() {
            if pending.statement >= index {
                pending.statement += 1;
            }
        }
        for (_, at) in &mut self.declarations {
            if *at >= index {
                *at += 1;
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
            let id = self.local(register)?;
            self.locals.push(id);
            let statement = if let Expr::Function(function) = &p.expression
                && self.is_named(function)
            {
                self.constraint(id, "".into(), self.context.hashes[&function.id]);
                Statement::LocalFunction {
                    variable: id,
                    function: function.clone(),
                }
            } else {
                let values = if p.expression == Expr::Nil {
                    vec![]
                } else {
                    vec![p.expression]
                };
                Statement::Local {
                    variables: vec![id],
                    values,
                }
            };
            let at = p.statement.min(self.statements.len());
            self.insert(at, statement);
            self.declarations.push((id, at));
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
        if let Some(&id) = self.locals.get(usize::from(register))
            && self.value_target != Some(register)
        {
            return self.assign(Expr::Local(id), expression);
        }
        if let Some((&top, _)) = self.pending.last_key_value()
            && top >= register
        {
            self.promote(top)?;
            if let Some(&id) = self.locals.get(usize::from(register)) {
                return self.assign(Expr::Local(id), expression);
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
                uses: self.analysis.use_count(pc, register),
            },
        );
        let following = self.analysis.code.get(self.analysis.next(pc));
        let excess_rhs = self.analysis.use_count(pc, register) == 0
            && following.is_some_and(|next| {
                let source = match next.op {
                    Op::Move if usize::from(next.a) < self.locals.len() => Some(next.b),
                    Op::SetGlobal | Op::SetUpvalue => Some(next.a),
                    Op::SetField | Op::SetTable
                        if next.c < 256 && !self.tables.contains_key(&next.a) =>
                    {
                        Some(next.c)
                    }
                    _ => None,
                };
                source.is_some_and(|source| source < register && self.pending.contains_key(&source))
            });
        if !self.value_mode
            && !excess_rhs
            && self.analysis.use_count(pc, register) != 1
            && !self
                .analysis
                .code
                .get(self.analysis.next(pc))
                .is_some_and(|i| i.is_test())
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
            let locals = if pc < self.block_end {
                self.locals.len()
            } else {
                self.block_start_locals
            };
            if writes.iter().all(|&r| usize::from(r) < locals) {
                continue;
            }
            return Ok(writes.iter().copied().min());
        }
        Ok(None)
    }
    fn prepare(&mut self, pc: usize, dest: Option<u16>) -> Result<()> {
        let i = self.analysis.code[pc];
        // Lua evaluates an index's object before its key, and assignment
        // addresses before the RHS. Earlier pending computations on the right
        // of that order must remain declarations rather than being moved.
        let order: Vec<u16> = match i.op {
            Op::GetTable => vec![i.b, i.c],
            Op::SetTable => vec![i.a, i.b, i.c],
            Op::SetField => vec![i.a, i.c],
            _ => vec![],
        };
        let mut latest = None;
        let mut promote_order = None;
        for register in order {
            if let Some(p) = self.pending.get(&register) {
                if latest.is_some_and(|start| start > p.start) {
                    promote_order = Some(promote_order.map_or(register, |r: u16| r.max(register)));
                }
                latest = Some(latest.map_or(p.start, |start: usize| start.max(p.start)));
            }
        }
        if let Some(register) = promote_order {
            self.promote(register)?;
        }
        if i.op == Op::SetField
            && !self.tables.contains_key(&i.a)
            && let Some(value) = self.pending.get(&i.c)
        {
            let start = value.start;
            let mut previous = None;
            for q in 0..start {
                self.charge(1)?;
                for index in instruction_constants(self.analysis.code[q]) {
                    previous = Some(previous.map_or(index, |old: u32| old.max(index)));
                }
            }
            if previous.is_none_or(|old| u32::from(i.b) > old) {
                let mut rhs_precedes_key = false;
                for q in start..pc {
                    self.charge(1)?;
                    if instruction_constants(self.analysis.code[q])
                        .into_iter()
                        .any(|index| {
                            index < u32::from(i.b) && previous.is_none_or(|old| index > old)
                        })
                    {
                        rhs_precedes_key = true;
                        break;
                    }
                }
                if rhs_precedes_key {
                    self.promote(i.c)?;
                }
            }
        }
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
                Op::Test => constant && !self.value_mode,
                _ => false,
            };
            if self.pending.keys().any(|&u| u > r && !reads.contains(&u))
                || dest.is_some_and(|d| r < d && usize::from(d) >= self.locals.len())
                || first.is_some_and(|fw| r < fw && usize::from(fw) > self.locals.len())
                || fold_risk
                || (i.is_test() && !self.value_mode && p.uses != 1)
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
        self.implicit_scope_end(pc)?;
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
            GetUpvalue => {
                let id = *self
                    .upvalues
                    .get(i.b as usize)
                    .ok_or_else(|| Error::new("unknown upvalue"))?;
                self.push(i.a, Expr::Upvalue(id), pc, pc, false, false)?;
            }
            SetUpvalue => {
                self.prepare(pc, None)?;
                let value = self.take(i.a)?.expression;
                let id = *self
                    .upvalues
                    .get(i.b as usize)
                    .ok_or_else(|| Error::new("unknown upvalue"))?;
                self.assign(Expr::Upvalue(id), value)?;
            }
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
                self.assign(Expr::Global(self.name(i.bx)?), v.expression)?;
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
                    let table = self.tables.get_mut(&i.a).ok_or_else(|| {
                        Error::new("table constructor closed during operand recovery")
                    })?;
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
                self.assign(Expr::Index(Box::new(obj), Box::new(key)), v.expression)?;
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
                    uses: 1,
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
            Closure => return self.closure(pc),
            Close => {
                self.promote_all()?;
                let base = usize::from(i.a);
                if base < self.local_start || base > self.locals.len() {
                    return Err(Error::new(
                        "CLOSE falls outside active non-parameter locals",
                    ));
                }
                let index = self
                    .declarations
                    .iter()
                    .filter(|(id, _)| usize::from(self.context.variables[*id].register) >= base)
                    .map(|(_, at)| *at)
                    .min()
                    .ok_or_else(|| Error::new("CLOSE has no matching local declaration"))?;
                let body = self.statements.split_off(index);
                self.statements.push(Statement::Do(body));
                self.declarations.retain(|(id, at)| {
                    usize::from(self.context.variables[*id].register) < base && *at < index
                });
                self.locals.truncate(base);
            }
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
                self.tables
                    .get_mut(&i.a)
                    .ok_or_else(|| Error::new("table constructor closed during operand recovery"))?
                    .absorbed += 1;
                if i.b == 0 {
                    self.close_table(i.a, true)?;
                }
            }
            Vararg => match i.b {
                0 => self.push(i.a, Expr::Vararg, pc, pc, false, true)?,
                2 => self.push(i.a, Expr::Vararg, pc, pc, true, false)?,
                n if n > 2 => {
                    let count = n - 1;
                    let mut cursor = next;
                    let mut targets = vec![];
                    for register in (i.a..i.a + count).rev() {
                        let Some(store) = self.analysis.code.get(cursor) else {
                            break;
                        };
                        if store.op != Move || store.b != register || store.a >= i.a {
                            break;
                        }
                        targets.push(store.a);
                        cursor = self.analysis.next(cursor);
                    }
                    if targets.len() == usize::from(count) {
                        if i.a > 0 {
                            self.promote(i.a - 1)?;
                        }
                        if self.locals.len() == usize::from(i.a) {
                            let targets = targets
                                .into_iter()
                                .rev()
                                .map(|r| Expr::Local(self.locals[usize::from(r)]))
                                .collect();
                            self.statement(Statement::Assign {
                                targets,
                                values: vec![Expr::Vararg],
                            })?;
                            return Ok(cursor);
                        }
                    }
                    self.group(i.a, count, Expr::Vararg)?;
                }
                _ => return Err(Error::new("zero-result VARARG recovery is not implemented")),
            },
            Return => {
                if i.b == 2
                    && self.pending.get(&i.a).is_some_and(|p| {
                        matches!(p.expression, Expr::Local(_))
                            && self.analysis.code[p.start].op == Op::Move
                    })
                {
                    self.promote(i.a)?;
                }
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
        if matches!(i.op, Move | SetTable | SetField) {
            self.parallel_assignment(next)?;
        }
        Ok(next)
    }

    fn implicit_scope_end(&mut self, pc: usize) -> Result<()> {
        if !self.pending.is_empty() {
            return Ok(());
        }
        let Some(&register) = self.analysis.writes[pc].iter().min() else {
            return Ok(());
        };
        let base = usize::from(register);
        if base < self.block_start_locals || base >= self.locals.len() {
            return Ok(());
        }
        let mut cursor = self.analysis.next(pc);
        while cursor < self.block_end {
            self.charge(1)?;
            let instruction = self.analysis.code[cursor];
            if self.analysis.reads[cursor].contains(&register) {
                if matches!(instruction.op, Op::Call | Op::TailCall) && instruction.a == register {
                    let Some(index) = self
                        .declarations
                        .iter()
                        .filter(|(id, _)| usize::from(self.context.variables[*id].register) >= base)
                        .map(|(_, at)| *at)
                        .min()
                    else {
                        return Ok(());
                    };
                    let body = self.statements.split_off(index);
                    self.statements.push(Statement::Do(body));
                    self.locals.truncate(base);
                    self.declarations.retain(|(id, at)| {
                        usize::from(self.context.variables[*id].register) < base && *at < index
                    });
                }
                break;
            }
            if self.analysis.writes[cursor].contains(&register)
                || instruction.is_test()
                || matches!(instruction.op, Op::Jump | Op::Return | Op::TailCall)
            {
                break;
            }
            cursor = self.analysis.next(cursor);
        }
        Ok(())
    }

    fn parallel_assignment(&mut self, next: usize) -> Result<()> {
        // The compiler saves overlapping LHS addresses and RHS locals in
        // temporary registers, then stores targets right to left. Those
        // snapshots are not source-level locals and must die with the stores.
        let end = self.statements.len();
        let mut start = end;
        while start > 0
            && matches!(&self.statements[start - 1], Statement::Assign { targets, values } if targets.len() == 1 && values.len() == 1)
        {
            self.charge(1)?;
            start -= 1;
        }
        if end - start < 2 {
            return Ok(());
        }
        let mut declarations = start;
        let mut aliases = BTreeMap::new();
        let target_floor = self.statements[start..]
            .iter()
            .filter_map(|s| match s {
                Statement::Assign { targets, .. } => match targets[0] {
                    Expr::Local(id) => Some(usize::from(self.context.variables[id].register) + 1),
                    _ => None,
                },
                _ => None,
            })
            .max()
            .unwrap_or(0);
        while declarations > 0 {
            self.charge(1)?;
            let Statement::Local { variables, values } = &self.statements[declarations - 1] else {
                break;
            };
            if variables.len() != 1 || values.len() > 1 {
                break;
            }
            let value = values.first().cloned().unwrap_or(Expr::Nil);
            if !matches!(
                value,
                Expr::Local(_) | Expr::Nil | Expr::Bool(_) | Expr::Number(_) | Expr::String(_)
            ) {
                break;
            }
            let id = variables[0];
            let register = usize::from(self.context.variables[id].register);
            if register < target_floor
                || register + aliases.len() + 1 != self.locals.len()
                || matches!(value, Expr::Local(source) if usize::from(self.context.variables[source].register) >= register)
            {
                break;
            }
            aliases.insert(id, value);
            declarations -= 1;
        }
        if aliases.is_empty() {
            return Ok(());
        }
        let base = self.locals.len() - aliases.len();
        if aliases
            .values()
            .any(|value| matches!(value, Expr::Local(id) if usize::from(self.context.variables[*id].register) >= base))
        {
            return Ok(());
        }
        for id in aliases.keys() {
            let register = self.context.variables[*id].register;
            let mut cursor = next;
            while cursor < self.block_end {
                self.charge(1)?;
                if self.analysis.reads[cursor].contains(&register) {
                    return Ok(());
                }
                if self.analysis.writes[cursor].contains(&register) {
                    break;
                }
                if self.analysis.code[cursor].is_test() || self.analysis.code[cursor].op == Op::Jump
                {
                    return Ok(());
                }
                cursor = self.analysis.next(cursor);
            }
        }
        let Statement::Assign { values, .. } = &self.statements[end - 1] else {
            unreachable!()
        };
        if !matches!(values[0], Expr::Local(id) if aliases.contains_key(&id)) {
            return Ok(());
        }
        let mut targets = vec![];
        let mut values = vec![];
        let mut assigned = BTreeSet::new();
        let mut used_aliases = BTreeSet::new();
        for statement in &self.statements[start..] {
            let Statement::Assign {
                targets: ts,
                values: vs,
            } = statement
            else {
                unreachable!()
            };
            let Some(value) = snapshot_expression(&vs[0], &aliases, &assigned, &mut used_aliases)
            else {
                return Ok(());
            };
            let target = match &ts[0] {
                Expr::Local(id) if usize::from(self.context.variables[*id].register) < base => {
                    assigned.insert(*id);
                    Expr::Local(*id)
                }
                Expr::Index(object, key) => {
                    let Some(object) =
                        snapshot_expression(object, &aliases, &assigned, &mut used_aliases)
                    else {
                        return Ok(());
                    };
                    let Some(key) =
                        snapshot_expression(key, &aliases, &assigned, &mut used_aliases)
                    else {
                        return Ok(());
                    };
                    Expr::Index(Box::new(object), Box::new(key))
                }
                _ => return Ok(()),
            };
            targets.push(target);
            values.push(value);
        }
        if !aliases.values().any(|value| match value {
            Expr::Local(id) => assigned.contains(id),
            _ => true,
        }) {
            return Ok(());
        }
        targets.reverse();
        values.reverse();
        let high = used_aliases
            .iter()
            .map(|id| self.context.variables[*id].register)
            .max()
            .unwrap_or(0);
        let mut excess: Vec<_> = aliases
            .iter()
            .filter(|(id, _)| !used_aliases.contains(id))
            .collect();
        if excess
            .iter()
            .any(|(id, _)| self.context.variables[**id].register < high)
        {
            return Ok(());
        }
        excess.sort_by_key(|(id, _)| self.context.variables[**id].register);
        values.extend(excess.into_iter().map(|(_, value)| value.clone()));
        self.statements.truncate(declarations);
        self.statements.push(Statement::Assign { targets, values });
        self.locals.truncate(base);
        self.declarations
            .retain(|(id, _)| !aliases.contains_key(id));
        Ok(())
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
            let id = self.local(r)?;
            self.locals.push(id);
            variables.push(id);
        }
        self.statements.push(Statement::Local {
            variables: variables.clone(),
            values: vec![expression],
        });
        for id in variables {
            self.declarations.push((id, self.statements.len() - 1));
        }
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
            if let Some(target) = self.generic_target(next)
                && i.c >= 2
                && i.a + i.c - 1 == self.analysis.code[target].a + 3
            {
                self.iterator_call = Some((i.a, call));
                return Ok(next);
            }
            if i.c > 2 {
                let count = i.c - 1;
                let mut at = next;
                let mut stores = vec![];
                for result in (i.a..i.a + count).rev() {
                    let Some(&store) = self.analysis.code.get(at) else {
                        break;
                    };
                    let matches = match store.op {
                        Op::Move => store.b == result && store.a < i.a,
                        Op::SetGlobal | Op::SetUpvalue => store.a == result,
                        Op::SetField => store.c == result && store.a < i.a,
                        Op::SetTable => {
                            store.c == result
                                && store.a < i.a
                                && (Instruction::is_constant(store.b) || store.b < i.a)
                        }
                        _ => false,
                    };
                    if !matches {
                        break;
                    }
                    stores.push(store);
                    at = self.analysis.next(at);
                }
                if stores.len() == usize::from(count) {
                    let mut prefixes = vec![];
                    let mut register = i.a;
                    while register > 0 {
                        let Some(store) = self.analysis.code.get(at).copied() else {
                            break;
                        };
                        let source = register - 1;
                        if store.op != Op::Move
                            || store.b != source
                            || usize::from(store.a) >= self.locals.len()
                            || usize::from(source) < self.locals.len()
                            || !self.pending.contains_key(&source)
                        {
                            break;
                        }
                        stores.push(store);
                        prefixes.push(source);
                        register -= 1;
                        at = self.analysis.next(at);
                    }
                    if let Some(first) = self.first_write(at)?
                        && first > 0
                        && i.a > 0
                    {
                        self.promote((first - 1).min(i.a - 1))?;
                    }
                    if let Some(top) = stores
                        .iter()
                        .filter(|s| s.op == Op::Move)
                        .map(|s| s.a)
                        .max()
                    {
                        self.promote(top)?;
                    }
                    stores.reverse();
                    let mut values = vec![];
                    for register in prefixes.into_iter().rev() {
                        values.push(self.take(register)?.truncated());
                    }
                    values.push(call);
                    let mut targets = vec![];
                    for store in stores {
                        targets.push(match store.op {
                            Op::Move => {
                                Expr::Local(*self.locals.get(usize::from(store.a)).ok_or_else(
                                    || Error::new("multiple-assignment local is unknown"),
                                )?)
                            }
                            Op::SetGlobal => Expr::Global(self.name(store.bx)?),
                            Op::SetUpvalue => Expr::Upvalue(self.upvalues[usize::from(store.b)]),
                            Op::SetField | Op::SetTable => {
                                let obj = self.take(store.a)?.expression;
                                let key = if store.op == Op::SetField {
                                    self.constant(store.b.into())?
                                } else {
                                    self.rk(store.b)?.expression
                                };
                                Expr::Index(Box::new(obj), Box::new(key))
                            }
                            _ => unreachable!(),
                        });
                    }
                    self.promote_all()?;
                    self.statements.push(Statement::Assign { targets, values });
                    return Ok(at);
                }
            }
            match i.c {
                0 => self.push(i.a, call, pc, p.start, false, true)?,
                1 => self.statement(Statement::Call(call))?,
                2 => self.push(i.a, call, pc, p.start, true, false)?,
                n => self.group(i.a, n - 1, call)?,
            }
        }
        Ok(next)
    }
    fn closure(&mut self, pc: usize) -> Result<usize> {
        let i = self.analysis.code[pc];
        let index = i.bx as usize;
        let child = &self.prototype.children[index];
        let analysis = &self.analysis.children[index];
        let next = self.analysis.next(pc);
        let data = &self.analysis.code[pc + 1..next];
        if data.len() != child.upvalues as usize {
            return Err(Error::new(
                "closure capture payload count differs from child upvalues",
            ));
        }
        let self_capture = data.iter().any(|d| d.a == 1 && d.bx == u32::from(i.a))
            && usize::from(i.a) >= self.locals.len()
            && !self.pending.contains_key(&i.a);
        for capture in data {
            if capture.a == 1 && self.pending.contains_key(&(capture.bx as u16)) {
                self.promote(capture.bx as u16)?;
            }
        }
        let self_variable = if self_capture {
            self.promote_all()?;
            if usize::from(i.a) != self.locals.len() {
                return Err(Error::new("recursive local function has a register gap"));
            }
            let id = self.local(i.a)?;
            self.locals.push(id);
            Some(id)
        } else {
            None
        };
        let mut upvalues = vec![];
        for capture in data {
            let id = if capture.a == 1 {
                self.locals.get(capture.bx as usize)
            } else {
                self.upvalues.get(capture.bx as usize)
            }
            .copied()
            .ok_or_else(|| Error::new("capture of an unknown local or upvalue"))?;
            upvalues.push(id);
        }
        let function = recover_function(child, analysis, upvalues, self.context)?;
        if let Some(id) = self_variable {
            // A short original name can collide with the anonymous hash. The
            // self capture still requires local-function syntax and its hash.
            self.constraint(id, String::new(), self.context.hashes[&function.id]);
            let at = self.statements.len();
            self.declarations.push((id, at));
            self.statements.push(Statement::LocalFunction {
                variable: id,
                function,
            });
        } else {
            let named = self.is_named(&function);
            self.push(i.a, Expr::Function(function), pc, pc, false, false)?;
            let store = self
                .analysis
                .code
                .get(next)
                .is_some_and(|next| match next.op {
                    Op::SetGlobal | Op::SetUpvalue => next.a == i.a,
                    Op::SetField | Op::SetTable => next.c == i.a,
                    Op::Move => next.b == i.a && usize::from(next.a) < self.locals.len(),
                    _ => false,
                });
            if named && !store && self.pending.contains_key(&i.a) {
                self.promote(i.a)?;
            }
        }
        Ok(next)
    }
}

fn resolve_method_expression(
    expression: &mut Expr,
    context: &mut Context,
    depth: usize,
) -> Result<()> {
    if depth >= MAX_DEPTH {
        return Err(Error::new("method resolution nesting limit exceeded"));
    }
    context.work = context
        .work
        .checked_sub(1)
        .ok_or_else(|| Error::new("source recovery work limit exceeded"))?;
    match expression {
        Expr::Function(function) => {
            resolve_method_statements(&mut function.body, context, depth + 1)?
        }
        Expr::Paren(e) | Expr::Unary(_, e) => resolve_method_expression(e, context, depth + 1)?,
        Expr::Binary(_, l, r) | Expr::Index(l, r) => {
            resolve_method_expression(l, context, depth + 1)?;
            resolve_method_expression(r, context, depth + 1)?;
        }
        Expr::Concat(values) => {
            for value in values {
                resolve_method_expression(value, context, depth + 1)?;
            }
        }
        Expr::Call { function, args, .. } => {
            resolve_method_expression(function, context, depth + 1)?;
            for value in args {
                resolve_method_expression(value, context, depth + 1)?;
            }
        }
        Expr::Table(items) => {
            for item in items {
                if let Some(key) = &mut item.key {
                    resolve_method_expression(key, context, depth + 1)?;
                }
                resolve_method_expression(&mut item.value, context, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn resolve_method_statements(block: &mut Block, context: &mut Context, depth: usize) -> Result<()> {
    if depth >= MAX_DEPTH {
        return Err(Error::new("method resolution nesting limit exceeded"));
    }
    for statement in block {
        context.work = context
            .work
            .checked_sub(1)
            .ok_or_else(|| Error::new("source recovery work limit exceeded"))?;
        match statement {
            Statement::Function {
                target,
                method,
                function,
            } => {
                if !*method && !function.parameters.is_empty() {
                    let mut parts = vec![];
                    let mut head = &*target;
                    while let Expr::Index(object, key) = head {
                        let Expr::String(key) = &**key else {
                            break;
                        };
                        parts.push(
                            String::from_utf8(key.clone())
                                .map_err(|_| Error::new("invalid function field name"))?,
                        );
                        head = object;
                    }
                    let root = match head {
                        Expr::Local(id) | Expr::Upvalue(id) => {
                            Some(context.variables[*id].name.clone())
                        }
                        Expr::Global(name) => Some(name.clone()),
                        _ => None,
                    };
                    if let Some(root) = root
                        && !parts.is_empty()
                    {
                        parts.reverse();
                        let dotted = format!("{root}.{}", parts.join("."));
                        let hash = context.hashes[&function.id];
                        if names::named_hash(&context.identity, &dotted) != hash {
                            let (parent, last) = dotted.rsplit_once('.').unwrap();
                            if names::named_hash(&context.identity, &format!("{parent}:{last}"))
                                == hash
                            {
                                *method = true;
                                let parameter = &mut context.variables[function.parameters[0]];
                                parameter.name = "self".into();
                                parameter.fixed = true;
                            }
                        }
                    }
                }
                resolve_method_statements(&mut function.body, context, depth + 1)?;
            }
            Statement::LocalFunction { function, .. } => {
                resolve_method_statements(&mut function.body, context, depth + 1)?
            }
            Statement::Local { values, .. } | Statement::Return(values) => {
                for value in values {
                    resolve_method_expression(value, context, depth + 1)?;
                }
            }
            Statement::Assign { targets, values } => {
                for value in targets.iter_mut().chain(values) {
                    resolve_method_expression(value, context, depth + 1)?;
                }
            }
            Statement::Call(value) => resolve_method_expression(value, context, depth + 1)?,
            Statement::Do(body) => resolve_method_statements(body, context, depth + 1)?,
            Statement::If {
                condition,
                then_body,
                else_body,
            } => {
                resolve_method_expression(condition, context, depth + 1)?;
                resolve_method_statements(then_body, context, depth + 1)?;
                if let Some(body) = else_body {
                    resolve_method_statements(body, context, depth + 1)?;
                }
            }
            Statement::While { condition, body } | Statement::Repeat { body, condition } => {
                resolve_method_expression(condition, context, depth + 1)?;
                resolve_method_statements(body, context, depth + 1)?;
            }
            Statement::NumericFor {
                initial,
                limit,
                step,
                body,
                ..
            } => {
                resolve_method_expression(initial, context, depth + 1)?;
                resolve_method_expression(limit, context, depth + 1)?;
                if let Some(value) = step {
                    resolve_method_expression(value, context, depth + 1)?;
                }
                resolve_method_statements(body, context, depth + 1)?;
            }
            Statement::GenericFor { values, body, .. } => {
                for value in values {
                    resolve_method_expression(value, context, depth + 1)?;
                }
                resolve_method_statements(body, context, depth + 1)?;
            }
            Statement::Break | Statement::Comment(_) => {}
        }
    }
    Ok(())
}

fn snapshot_expression(
    expression: &Expr,
    aliases: &BTreeMap<VariableId, Expr>,
    assigned: &BTreeSet<VariableId>,
    used: &mut BTreeSet<VariableId>,
) -> Option<Expr> {
    Some(match expression {
        Expr::Local(id) => {
            if let Some(source) = aliases.get(id) {
                used.insert(*id);
                source.clone()
            } else if assigned.contains(id) {
                return None;
            } else {
                expression.clone()
            }
        }
        Expr::Index(l, r) => Expr::Index(
            Box::new(snapshot_expression(l, aliases, assigned, used)?),
            Box::new(snapshot_expression(r, aliases, assigned, used)?),
        ),
        Expr::Binary(op, l, r) => Expr::Binary(
            *op,
            Box::new(snapshot_expression(l, aliases, assigned, used)?),
            Box::new(snapshot_expression(r, aliases, assigned, used)?),
        ),
        Expr::Unary(op, value) => Expr::Unary(
            *op,
            Box::new(snapshot_expression(value, aliases, assigned, used)?),
        ),
        Expr::Paren(value) => Expr::Paren(Box::new(snapshot_expression(
            value, aliases, assigned, used,
        )?)),
        Expr::Nil
        | Expr::Bool(_)
        | Expr::Number(_)
        | Expr::String(_)
        | Expr::Upvalue(_)
        | Expr::Global(_) => expression.clone(),
        _ => return None,
    })
}

fn instruction_constants(i: Instruction) -> Vec<u32> {
    use Op::*;
    match i.op {
        LoadK | GetGlobal | SetGlobal => vec![i.bx],
        GetField => vec![u32::from(i.c)],
        SelfOp => (i.c >= 256)
            .then_some(u32::from(i.c.saturating_sub(256)))
            .into_iter()
            .collect(),
        SetField => std::iter::once(u32::from(i.b))
            .chain((i.c >= 256).then_some(u32::from(i.c.saturating_sub(256))))
            .collect(),
        GetTable => (i.c >= 256)
            .then_some(u32::from(i.c.saturating_sub(256)))
            .into_iter()
            .collect(),
        SetTable | Add | Sub | Mul | Div | Mod | Pow | Eq | Lt | Le => [i.b, i.c]
            .into_iter()
            .filter(|&r| r >= 256)
            .map(|r| u32::from(r - 256))
            .collect(),
        _ => vec![],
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

fn negate(expression: Expr) -> Expr {
    match expression {
        Expr::Unary(Unary::Not, value) => *value,
        Expr::Binary(Binary::Eq, left, right) => Expr::Binary(Binary::Ne, left, right),
        Expr::Binary(Binary::Ne, left, right) => Expr::Binary(Binary::Eq, left, right),
        other => Expr::Unary(Unary::Not, Box::new(other)),
    }
}

fn fb2int(value: u16) -> u64 {
    let exponent = (value >> 3) & 31;
    if exponent == 0 {
        u64::from(value)
    } else {
        u64::from((value & 7) + 8) << (exponent - 1)
    }
}
