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
    bytecode::{Constant, MAX_DEPTH, MAX_ITEMS, Prototype, Target},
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

pub(super) fn recover(
    p: &Prototype,
    analysis: &Analysis,
    identity: &str,
    target: Target,
) -> Result<Program> {
    recover_with_hash_names(p, analysis, identity, target, &[])
}

pub(super) fn recover_with_hash_names(
    p: &Prototype,
    analysis: &Analysis,
    identity: &str,
    target: Target,
    hash_names: &[String],
) -> Result<Program> {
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
        anon_hash: crate::hash::function_hash_for_target(identity, None, target),
        target,
        work: super::analysis::MAX_WORK,
        value_depth: 0,
        hash_names: BTreeMap::new(),
        hash_words: Default::default(),
        hash_prefixes: None,
        used_names: BTreeSet::new(),
    };
    if target.generation() == crate::bytecode::Generation::T8 {
        for name in hash_names {
            context
                .hash_names
                .entry(crate::hash::xhash(name.as_bytes()))
                .or_insert_with(|| name.as_bytes().to_vec());
        }
        context.hash_words = std::sync::Arc::new(hashes::collect_preimages(
            p,
            &mut context.hash_names,
            &mut context.work,
        )?);
    }
    collect_globals(p, &mut context.globals, target)?;
    context.used_names = context.globals.clone();
    let mut main = recover_function(p, analysis, vec![], &mut context)?;
    names::solve(
        &mut context.variables,
        identity,
        &context.constraints,
        &context.globals,
        &mut context.work,
        target,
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
    target: Target,
    anon_hash: u32,
    work: usize,
    value_depth: usize,
    hash_names: BTreeMap<u64, Vec<u8>>,
    hash_words: std::sync::Arc<Vec<Vec<u8>>>,
    hash_prefixes: Option<std::sync::Arc<std::collections::HashMap<u64, Vec<u8>>>>,
    used_names: BTreeSet<String>,
}

fn collect_globals(p: &Prototype, globals: &mut BTreeSet<String>, target: Target) -> Result<()> {
    for &raw in &p.code {
        let i = Instruction::decode_for_target(raw, target)?;
        if matches!(i.op, Op::GetGlobal | Op::SetGlobal) {
            let Some(Constant::String(Some(bytes))) = p.constants.get(i.bx as usize) else {
                return Err(Error::new("global name is not a string"));
            };
            let bytes = &bytes[..bytes.len() - 1];
            if !super::writer::is_identifier(bytes) {
                return Err(Error::new("global name is not a Lua identifier"));
            }
            globals.insert(
                String::from_utf8(bytes.to_vec())
                    .map_err(|_| Error::new("invalid UTF-8 in recovered identifier"))?,
            );
        }
    }
    for child in &p.children {
        collect_globals(child, globals, target)?;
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
    // Preserve a negated group's explicit NOT when combining later atoms.
    grouped: bool,
    // A jump to LOADBOOL labels produces a Boolean, whereas a jump to the
    // value join preserves the tested operand (including nil or false).
    materialized: bool,
    start: usize,
    fall: usize,
    jump: usize,
    fall_expr: Expr,
    jump_expr: Expr,
    value: Option<Expr>,
}

const VALUE_TRUE: usize = usize::MAX;
const VALUE_FALSE: usize = usize::MAX - 1;

mod boolean;
mod control;
mod exec;
mod hashes;
mod loops;
mod methods;
mod state;
mod tables;
mod values;

use boolean::negate;
use methods::resolve_method_statements;
use values::{expression_depth, instruction_constants};
