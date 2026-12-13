//! Boolean condition graphs and short-circuit value reconstruction.
use super::*;

impl Engine<'_, '_> {
    pub(super) fn condition_target(&mut self, end: usize, target: usize) -> Result<usize> {
        if target != end && self.jump_chain_contains(end, target)? {
            return Ok(end);
        }
        if target > end
            && end > 0
            && self.is_loop_exit(end - 1)?
            && let Some(exit) = self.loop_exit
            && self.jump_chain_contains(exit, target)?
        {
            return Ok(end - 1);
        }
        Ok(target)
    }

    pub(super) fn reduce_conditions(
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
                if b.value.is_none()
                    && b.materialized
                    && b.fall == VALUE_FALSE
                    && b.jump == VALUE_TRUE
                {
                    let expression = Expr::Unary(Unary::Not, Box::new(b.fall_expr.clone()));
                    nodes[k + 1].value = Some(expression);
                    merged = true;
                    break;
                }
                if let Some(value) = &b.value {
                    let value = if a.jump == VALUE_FALSE {
                        Expr::Binary(
                            Binary::And,
                            Box::new(if a.materialized && !a.grouped {
                                Expr::Unary(Unary::Not, Box::new(a.jump_expr.clone()))
                            } else {
                                a.fall_expr.clone()
                            }),
                            Box::new(value.clone()),
                        )
                    } else if a.jump == VALUE_TRUE {
                        Expr::Binary(
                            Binary::Or,
                            Box::new(if a.materialized && !a.grouped {
                                Expr::Unary(Unary::Not, Box::new(a.fall_expr.clone()))
                            } else {
                                a.jump_expr.clone()
                            }),
                            Box::new(value.clone()),
                        )
                    } else {
                        continue;
                    };
                    let value = if a.materialized && !a.grouped {
                        if let Expr::Binary(op @ (Binary::And | Binary::Or), left, right) = value {
                            if matches!(
                                right.as_ref(),
                                Expr::Unary(Unary::Not, _)
                                    | Expr::Bool(_)
                                    | Expr::Binary(
                                        Binary::Eq
                                            | Binary::Ne
                                            | Binary::Lt
                                            | Binary::Le
                                            | Binary::Gt
                                            | Binary::Ge,
                                        ..
                                    )
                            ) {
                                let complement = if op == Binary::And {
                                    &a.jump_expr
                                } else {
                                    &a.fall_expr
                                };
                                Expr::Unary(
                                    Unary::Not,
                                    Box::new(Expr::Binary(
                                        if op == Binary::And {
                                            Binary::Or
                                        } else {
                                            Binary::And
                                        },
                                        Box::new(complement.clone()),
                                        Box::new(negate(*right)),
                                    )),
                                )
                            } else {
                                Expr::Binary(op, left, right)
                            }
                        } else {
                            value
                        }
                    } else {
                        value
                    };
                    expression_depth(&value, 0)?;
                    nodes[k] = ConditionNode {
                        grouped: a.grouped || b.grouped,
                        start: a.start,
                        fall: b.fall,
                        jump: b.jump,
                        fall_expr: Expr::Bool(false),
                        jump_expr: Expr::Bool(true),
                        value: Some(value),
                        materialized: false,
                    };
                    nodes.remove(k + 1);
                    merged = true;
                    break;
                }
                // A Boolean prefix can feed a raw value operand. A raw prefix
                // feeding a separately materialized Boolean must retain that
                // inner boundary rather than Booleanizing the raw prefix.
                if a.jump == b.jump
                    && a.materialized != b.materialized
                    && (!a.materialized || a.grouped || a.jump != VALUE_TRUE)
                {
                    continue;
                }
                let (mut fall_expr, jump_expr) = if a.jump == b.jump {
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
                // A physical NOT tested with inverted polarity closes an
                // explicitly negated group. Flattening its complement into
                // later OR atoms would remove that NOT during recompilation.
                let closing_not = b.materialized
                    && (a.jump != b.jump || a.materialized)
                    && matches!(&b.fall_expr, Expr::Unary(Unary::Not, inner)
                        if matches!(&**inner, Expr::Unary(Unary::Not, _)));
                if closing_not {
                    fall_expr = Expr::Unary(Unary::Not, Box::new(jump_expr.clone()));
                }
                expression_depth(&fall_expr, 0)?;
                expression_depth(&jump_expr, 0)?;
                nodes[k] = ConditionNode {
                    grouped: a.grouped || b.grouped || closing_not,
                    start: a.start,
                    fall: b.fall,
                    jump: b.jump,
                    fall_expr,
                    jump_expr,
                    value: None,
                    // Booleanizing a nil prefix would fold away its explicit
                    // LOADNIL/TEST when this graph becomes an operand value.
                    materialized: b.materialized
                        && (a.jump != b.jump || a.materialized)
                        && !condition_contains_nil(&a.fall_expr, &mut self.context.work)?,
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

    pub(super) fn condition_test(&mut self, start: usize, end: usize) -> Result<Option<usize>> {
        let mut test = start;
        let mut constructors: BTreeSet<_> = self.tables.keys().copied().collect();
        while test < end && !self.analysis.code[test].is_test() {
            self.charge(1)?;
            let i = self.analysis.code[test];
            let constructor_store = matches!(i.op, Op::SetField | Op::SetTable | Op::SetList)
                && constructors.contains(&i.a);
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
            ) && !constructor_store
                || (i.op == Op::Call && i.c == 1)
                || (i.op == Op::LoadBool && i.c != 0)
            {
                return Ok(None);
            }
            // Constructor stores in an expression's call arguments are not
            // statements. Stop treating a register as a constructor when its
            // value is overwritten or passed to a call.
            self.charge(self.analysis.writes[test].len() + self.analysis.reads[test].len())?;
            for r in &self.analysis.writes[test] {
                constructors.remove(r);
            }
            if i.op == Op::NewTable {
                constructors.insert(i.a);
            } else if i.op == Op::Call {
                for r in &self.analysis.reads[test] {
                    constructors.remove(r);
                }
            }
            test = self.analysis.next(test);
        }
        Ok((test < end).then_some(test))
    }

    pub(super) fn try_value(&mut self, pc: usize, end: usize) -> Result<Option<usize>> {
        if self.context.value_depth >= MAX_DEPTH {
            return Err(Error::new("value reconstruction nesting limit exceeded"));
        }
        self.context.value_depth += 1;
        let result = self.try_value_inner(pc, end);
        self.context.value_depth -= 1;
        result
    }

    fn preserve_boolean_operands(
        &mut self,
        pc: usize,
        register: u16,
        final_pc: usize,
        leaf_end: usize,
    ) -> Result<()> {
        let first = self.analysis.code[pc];
        // A tested definition read again on the value's fallthrough is a
        // surviving local. Taking it as a temporary would consume it at the
        // first test and lose the later operand (including assignment RHSs
        // whose result register lies below that local).
        let constructor_floor = if self.analysis.reads[pc]
            .iter()
            .any(|r| self.tables.contains_key(r))
        {
            self.first_write(final_pc)?
        } else {
            None
        };
        if let Some(top) = self.analysis.reads[pc]
            .iter()
            .copied()
            .filter(|r| {
                *r != register
                    && self.pending.get(r).is_some_and(|p| {
                        p.uses
                            .saturating_sub(self.tables.get(r).map_or(0, |t| t.absorbed))
                            > 1
                            || (self.tables.contains_key(r)
                                && constructor_floor.is_some_and(|floor| *r < floor))
                            || self
                                .pending
                                .keys()
                                .any(|other| *other > *r && *other < register)
                    })
            })
            .max()
        {
            self.promote(top)?;
        }
        if first.op == Op::Test
            && pc > 0
            && self.analysis.code[pc - 1].op == Op::LoadBool
            && self.pending.get(&first.a).is_some_and(|p| p.uses > 1)
        {
            self.promote(first.a)?;
        }
        // Values computed before the first test cannot move into one of its
        // conditional operands. Retain a pending definition whose first access
        // in this region is a later read, before any overwrite. This includes
        // an already evaluated second call in `a and ... and b`.
        let mut before: BTreeSet<_> = self
            .pending
            .keys()
            .copied()
            .filter(|r| !self.analysis.reads[pc].contains(r) && *r != register)
            .collect();
        let mut evaluated = None;
        for q in pc + 1..leaf_end {
            self.charge(self.analysis.reads[q].len() + self.analysis.writes[q].len() + 1)?;
            for r in &self.analysis.reads[q] {
                if before.remove(r) {
                    evaluated = Some(evaluated.map_or(*r, |old: u16| old.max(*r)));
                }
            }
            for r in &self.analysis.writes[q] {
                before.remove(r);
            }
        }
        if let Some(top) = evaluated {
            self.promote(top)?;
        }
        Ok(())
    }

    fn guarded_value(&mut self, pc: usize, final_pc: usize) -> Result<Option<usize>> {
        let first = self.analysis.code[pc];
        if first.op == Op::Test
            && final_pc == pc + 2
            && let Some(store) = self.analysis.code.get(final_pc).copied()
            && matches!(store.op, Op::SetField | Op::SetTable)
            && store.c >= 256
            && self
                .tables
                .get(&store.a)
                .is_some_and(|t| t.hashes < t.hash_limit)
        {
            self.prepare(pc, None)?;
            let guard = self.take(first.a)?;
            let start = guard.start(pc);
            let value = self.constant(u32::from(store.c - 256))?;
            let key = if store.op == Op::SetField {
                Value {
                    expression: self.constant(u32::from(store.b))?,
                    pending: None,
                }
            } else {
                self.rk(store.b)?
            };
            let sequence = key.start(final_pc).min(start);
            let prefix = Expr::Binary(
                if first.c == 0 {
                    Binary::And
                } else {
                    Binary::Or
                },
                Box::new(guard.expression),
                Box::new(if first.c == 0 {
                    Expr::Nil
                } else {
                    Expr::Bool(true)
                }),
            );
            self.table_item(
                store.a,
                TableItem {
                    key: Some(key.expression),
                    value: Expr::Binary(
                        if first.c == 0 {
                            Binary::Or
                        } else {
                            Binary::And
                        },
                        Box::new(prefix),
                        Box::new(value),
                    ),
                    sequence,
                },
            )?;
            let table = self
                .tables
                .get_mut(&store.a)
                .ok_or_else(|| Error::new("missing boolean table destination"))?;
            table.hashes += 1;
            table.absorbed += 1;
            return Ok(Some(self.analysis.next(final_pc)));
        }
        // Constant branches can collapse both edges onto a closure producer.
        // Retain the TEST/JMP as a redundant Boolean prefix, without turning
        // an enclosing call's callee/constructor operands into local variables.
        if first.op == Op::Test
            && final_pc == pc + 2
            && let Some(closure) = self.analysis.code.get(final_pc).copied()
            && closure.op == Op::Closure
            && usize::from(closure.a) >= self.locals.len()
        {
            let after = self.analysis.next(final_pc);
            if let Some(capture) = self.analysis.code[final_pc + 1..after]
                .iter()
                .filter(|c| c.a == 1 && self.pending.contains_key(&(c.bx as u16)))
                .map(|c| c.bx as u16)
                .max()
            {
                self.promote(capture)?;
            }
            self.prepare(pc, None)?;
            let guard = self.take(first.a)?;
            let start = guard.start(pc);
            let next = self.closure(final_pc)?;
            let pending = self
                .pending
                .get_mut(&closure.a)
                .ok_or_else(|| Error::new("guarded closure did not produce a pending value"))?;
            let function = std::mem::replace(&mut pending.expression, Expr::Nil);
            let prefix = Expr::Binary(
                if first.c == 0 {
                    Binary::And
                } else {
                    Binary::Or
                },
                Box::new(guard.expression),
                Box::new(if first.c == 0 {
                    Expr::Nil
                } else {
                    Expr::Bool(true)
                }),
            );
            pending.expression = Expr::Binary(
                if first.c == 0 {
                    Binary::Or
                } else {
                    Binary::And
                },
                Box::new(prefix),
                Box::new(function),
            );
            pending.start = start;
            return Ok(Some(next));
        }
        Ok(None)
    }

    pub(super) fn try_value_inner(&mut self, pc: usize, end: usize) -> Result<Option<usize>> {
        let first = self.analysis.code[pc];
        let jp = if first.op == Op::Jump { pc } else { pc + 1 };
        let mut final_pc = self.jump_target(jp)?;
        if let Some(next) = self.guarded_value(pc, final_pc)? {
            return Ok(Some(next));
        }
        if first.op == Op::TestSet && final_pc == pc + 2 && self.pending.contains_key(&first.a) {
            self.promote(first.a)?;
        }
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
        // Cache and closure capture DATA words belong to the preceding value
        // producer. Inspect its writes and use counts, not its final payload.
        let mut result_pc = final_pc - 1;
        while result_pc > pc && self.analysis.code[result_pc].op == Op::Data {
            self.charge(1)?;
            result_pc -= 1;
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
            let writes = &self.analysis.writes[result_pc];
            let last = self.analysis.code[result_pc];
            if matches!(last.op, Op::SetList | Op::SetField | Op::SetTable)
                && self.analysis.code[pc..final_pc]
                    .iter()
                    .any(|i| i.op == Op::NewTable && i.a == last.a)
            {
                (last.a, final_pc)
            } else if writes.len() != 1 {
                return Ok(None);
            } else {
                (
                    *writes
                        .first()
                        .ok_or_else(|| Error::new("missing boolean write"))?,
                    final_pc,
                )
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
        // An assignment to an earlier local can sit between a later local's
        // initializer and its first read. Preserve that untouched definition
        // before entering speculative value recovery.
        if usize::from(register) < self.locals.len() {
            let mut stable: BTreeSet<_> = self
                .pending
                .range(register + 1..)
                .map(|(&r, _)| r)
                .collect();
            for q in pc..final_pc {
                self.charge(self.analysis.writes[q].len() + self.analysis.reads[q].len() + 1)?;
                for r in &self.analysis.writes[q] {
                    stable.remove(r);
                }
                for r in &self.analysis.reads[q] {
                    stable.remove(r);
                }
            }
            if let Some(&top) = stable.last() {
                self.promote(top)?;
            }
        }
        // A comparison can consume its operand once while that operand's
        // local slot remains reserved in subsequent short-circuit branches.
        // Their first allocation above the tested pending value proves this
        // lifetime even when the Boolean result targets an earlier local.
        if (usize::from(register) < self.locals.len()
            || self.analysis.reads[pc].iter().any(|&r| r < register))
            && let Some(floor) = self.first_write_before(pc + 2, leaf_end)?
            && let Some(top) = self.analysis.reads[pc]
                .iter()
                .copied()
                .filter(|r| *r < floor && self.pending.contains_key(r))
                .max()
        {
            self.promote(top)?;
        }
        if first.op == Op::TestSet
            && first.b + 1 == register
            && let (Some(prefix), Some(excess)) =
                (self.pending.get(&first.b), self.pending.get(&register))
            && excess.uses == 0
            && prefix.statement == excess.statement
            && !matches!(prefix.expression, Expr::Function(_))
        {
            let excess = self
                .pending
                .remove(&register)
                .ok_or_else(|| Error::new("missing pending boolean value"))?;
            self.promote(first.b)?;
            if let Some(Statement::Local { values, .. }) = self.statements.last_mut() {
                values.push(excess.expression);
            } else {
                return Err(Error::new("discarded initializer has no local declaration"));
            }
        }
        // TEST plus the value's final consumer gives a temporary two uses.
        // Reusing its slot in the RHS distinguishes it from a surviving local.
        let temporary_result = first.op == Op::Test
            && first.a == register
            && self.pending.get(&register).is_some_and(|p| p.uses >= 2)
            && self
                .first_write_before(pc + 2, leaf_end)?
                .is_some_and(|r| r <= register);
        if !temporary_result
            && let Some(previous) = self.pending.get(&register)
            && (previous.uses > 1 || !self.analysis.reads[pc].contains(&register))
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
                .ok_or_else(|| Error::new("missing pending boolean register"))?;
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
        if first.op == Op::Test
            && first.a < register
            && let Some(store) = self.analysis.code.get(final_pc).copied()
            && store.op == Op::SetField
            && store.c == register
            && let Some(prefix) = self.pending.get(&first.a)
        {
            let start = prefix.start;
            let mut previous = None;
            for q in 0..start {
                self.charge(1)?;
                for index in instruction_constants(self.analysis.code[q]) {
                    previous = Some(previous.map_or(index, |old: u32| old.max(index)));
                }
            }
            let key = u32::from(store.b);
            let mut prefix_precedes_key = false;
            for q in start..pc {
                self.charge(1)?;
                prefix_precedes_key |= instruction_constants(self.analysis.code[q])
                    .iter()
                    .any(|index| *index < key && previous.is_none_or(|old| *index > old));
            }
            if previous.is_none_or(|old| key > old) && prefix_precedes_key {
                self.promote(first.a)?;
            }
        }
        self.preserve_boolean_operands(pc, register, final_pc, leaf_end)?;
        let initial = self.save()?;
        self.value_mode = true;
        self.value_target = Some(register);
        let result = self.value_region(pc, final_pc, leaf_end, register, labels);
        self.value_mode = initial.value_mode;
        self.value_target = initial.value_target;
        match result {
            Ok(expression) if self.statements.len() == initial.statements.len() => {
                // A discarded trailing initializer can leave a short-circuit
                // result above the declaration's real locals. Reuse as a call
                // base proves that register is scratch, not another local.
                if self.analysis.use_count(result_pc, register) == 0
                    && let Some((&lower, _)) = self.pending.range(..register).next_back()
                    && lower + 1 == register
                {
                    let mut cursor = final_pc;
                    let mut scratch_call = false;
                    while cursor < end {
                        self.charge(1)?;
                        let i = self.analysis.code[cursor];
                        if matches!(i.op, Op::Call | Op::TailCall | Op::SelfOp) {
                            scratch_call = i.a == register;
                            break;
                        }
                        if i.is_test() || matches!(i.op, Op::Jump | Op::Return | Op::Close) {
                            break;
                        }
                        cursor = self.analysis.next(cursor);
                    }
                    if scratch_call {
                        self.promote(lower)?;
                        if let Some(Statement::Local { values, .. }) = self.statements.last_mut() {
                            values.push(expression);
                            return Ok(Some(final_pc));
                        }
                        return Err(Error::new("discarded value has no initializer declaration"));
                    }
                }
                let start = self.analysis.reads[pc]
                    .iter()
                    .filter_map(|r| initial.pending.get(r).map(|p| p.start))
                    .min()
                    .unwrap_or(pc)
                    .min(pc);
                self.push(register, expression, result_pc, start, false, false)?;
                Ok(Some(final_pc))
            }
            _ => {
                self.restore(initial);
                Ok(None)
            }
        }
    }

    pub(super) fn value_region(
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
                        grouped: false,
                        start,
                        fall: VALUE_FALSE,
                        jump: VALUE_TRUE,
                        fall_expr: Expr::Bool(false),
                        jump_expr: Expr::Bool(true),
                        value: Some(value),
                        materialized: false,
                    });
                    start = q;
                    break;
                }
                let i = self.analysis.code[q];
                if q > pc
                    && i.is_test()
                    && ((self.tables.contains_key(&register)
                        && !self.analysis.reads[q].contains(&register))
                        || (i.op == Op::TestSet && i.a != register)
                        || (i.op == Op::Test
                            && i.a > register
                            && usize::from(i.a) >= self.locals.len()
                            && self.jump_target(q + 1)? < leaf_end
                            && !self.analysis.code[self.jump_target(q + 1)?].is_test()
                            && (!self.analysis.writes[self.jump_target(q + 1)?]
                                .contains(&register)
                                || self.analysis.reads[self.jump_target(q + 1)?].contains(&i.a))))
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
                        grouped: false,
                        start,
                        fall: q + 1,
                        jump,
                        fall_expr: Expr::Bool(false),
                        jump_expr: Expr::Bool(true),
                        value: None,
                        materialized: false,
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
                        grouped: false,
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
                        materialized: labels && (target == final_pc - 1 || target == final_pc - 2),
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
            if matches!(
                node.jump_expr,
                Expr::Binary(
                    Binary::Eq | Binary::Ne | Binary::Lt | Binary::Le | Binary::Gt | Binary::Ge,
                    ..
                )
            ) {
                Ok(node.jump_expr)
            } else {
                Ok(Expr::Unary(Unary::Not, Box::new(node.fall_expr)))
            }
        } else {
            Err(Error::new("value does not produce a result"))
        }
    }

    pub(super) fn threaded_value_end(&mut self, pc: usize, target: usize) -> Result<usize> {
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

    pub(super) fn statement_condition(
        &mut self,
        pc: usize,
        end: usize,
    ) -> Result<(Expr, usize, usize)> {
        let initial = self.save()?;
        let mut nodes = vec![];
        let mut states = vec![];
        let mut start = pc;
        while start < end {
            if start == pc && self.analysis.code[start].op == Op::Jump {
                let target = self.jump_target(start)?;
                nodes.push(ConditionNode {
                    grouped: false,
                    start,
                    fall: start + 1,
                    jump: self.condition_target(end, target)?,
                    fall_expr: Expr::Bool(false),
                    jump_expr: Expr::Bool(true),
                    value: None,
                    materialized: false,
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
            let Some(mut test) = self.condition_test(start, end)? else {
                break;
            };
            if self.analysis.code[test].op == Op::TestSet || test + 1 >= end {
                break;
            }
            let result = (|| -> Result<()> {
                let mut q = start;
                loop {
                    while q < test {
                        q = self.exec(q)?;
                    }
                    // An equality operand can itself be a materialized
                    // comparison: `a == (b == c)`. Its LOADBOOL pair belongs
                    // to the operand, not another statement-condition atom.
                    let target = self.jump_target(test + 1)?;
                    let mut operand_end = None;
                    for next in [target.saturating_add(1), target.saturating_add(2)] {
                        if next >= end || next < test + 4 {
                            continue;
                        }
                        let no = self.analysis.code[next - 2];
                        let yes = self.analysis.code[next - 1];
                        if no.op == Op::LoadBool
                            && no.b == 0
                            && no.c == 1
                            && yes.op == Op::LoadBool
                            && yes.b == 1
                            && yes.c == 0
                            && no.a == yes.a
                            && self.analysis.code[next].is_test()
                            && self.analysis.reads[next].contains(&no.a)
                            && self.try_value(test, next)? == Some(next)
                        {
                            operand_end = Some(next);
                            break;
                        }
                    }
                    if let Some(next) = operand_end {
                        q = next;
                        test = next;
                    } else {
                        break;
                    }
                }
                if self.analysis.code[test].op == Op::Test {
                    let target = self.jump_target(test + 1)?;
                    if target > test + 2
                        && target < end
                        && self.analysis.code[target].is_test()
                        && self.analysis.reads[target].contains(&self.analysis.code[test].a)
                        && self.try_value(test, target)?.is_some()
                    {
                        test = target;
                    }
                }
                let fall_expr = self.condition_expr(test)?;
                if self.pending.values().any(|p| p.start >= start) {
                    // A computation preceding this atom is used by a later
                    // atom, rather than by this test. Combining the graph
                    // would move it across a short-circuit edge. Keep the
                    // preceding atom as a branch and recover the local there.
                    return Err(Error::new("condition leaves an untested prefix value"));
                }
                if self.statements.len() != initial.statements.len() {
                    return Err(Error::new("statement in condition"));
                }
                let target = self.jump_target(test + 1)?;
                let jump = self.condition_target(end, target)?;
                nodes.push(ConditionNode {
                    grouped: false,
                    start,
                    fall: test + 2,
                    jump,
                    jump_expr: negate(fall_expr.clone()),
                    fall_expr,
                    value: None,
                    materialized: false,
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
            let then_target =
                if count > 1 && then_start < end && self.analysis.code[then_start].op == Op::Jump {
                    let target = self.jump_target(then_start)?;
                    self.condition_target(end, target)?
                } else {
                    then_start
                };
            let starts: BTreeSet<_> = nodes[1..count].iter().map(|n| n.start).collect();
            let exits: BTreeSet<_> = nodes[..count]
                .iter()
                .map(|n| n.jump)
                .filter(|j| *j != then_start && *j != then_target && !starts.contains(j))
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
            let mut graph = nodes[..count].to_vec();
            graph[count - 1].fall = then_target;
            if let Some(node) = self.reduce_conditions(graph)?
                && node.fall == then_target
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

    pub(super) fn condition_expr(&mut self, pc: usize) -> Result<Expr> {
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
                let start = right
                    .pending
                    .as_ref()
                    .ok_or_else(|| Error::new("missing right operand"))?
                    .start;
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
}

pub(super) fn negate(expression: Expr) -> Expr {
    match expression {
        Expr::Unary(Unary::Not, value) => *value,
        Expr::Binary(Binary::Eq, left, right) => Expr::Binary(Binary::Ne, left, right),
        Expr::Binary(Binary::Ne, left, right) => Expr::Binary(Binary::Eq, left, right),
        other => Expr::Unary(Unary::Not, Box::new(other)),
    }
}

// Only logical operands are examined: nil in a comparison or call argument
// does not trigger the unary-not constant folding that changes a condition.
fn condition_contains_nil(expression: &Expr, work: &mut usize) -> Result<bool> {
    *work = work
        .checked_sub(1)
        .ok_or_else(|| Error::new("source recovery work limit exceeded"))?;
    match expression {
        Expr::Nil => Ok(true),
        Expr::Unary(Unary::Not, inner) => condition_contains_nil(inner, work),
        Expr::Binary(Binary::And | Binary::Or, left, right) => {
            Ok(condition_contains_nil(left, work)? || condition_contains_nil(right, work)?)
        }
        _ => Ok(false),
    }
}
