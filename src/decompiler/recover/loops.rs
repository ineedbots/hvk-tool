//! Backward, numeric and generic loop reconstruction.
use super::*;

impl Engine<'_, '_> {
    pub(super) fn backward_loop(
        &mut self,
        header: usize,
        back: usize,
        depth: usize,
    ) -> Result<usize> {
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
                            grouped: false,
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
                            materialized: false,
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
                    grouped: false,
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
                    materialized: false,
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

    pub(super) fn numeric_for(&mut self, pc: usize, end: usize, depth: usize) -> Result<usize> {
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

    pub(super) fn generic_target(&self, pc: usize) -> Option<usize> {
        let target = self.jump_target(pc).ok()?;
        (target > pc
            && self.analysis.code.get(target)?.op == Op::TForLoop
            && self.jump_target(target + 1).ok()? == pc + 1)
            .then_some(target)
    }

    pub(super) fn generic_for(&mut self, pc: usize, end: usize, depth: usize) -> Result<usize> {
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
}
