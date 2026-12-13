//! Blocks, conditional statements, assignments and lexical scope boundaries.
use super::*;

impl Engine<'_, '_> {
    pub(super) fn block(&mut self, mut pc: usize, end: usize, depth: usize) -> Result<()> {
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

    pub(super) fn branch(&mut self, start: usize, end: usize, depth: usize) -> Result<Block> {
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

    pub(super) fn store_group(&mut self, pc: usize, end: usize) -> Result<Option<usize>> {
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
        if let Some(first) = self.first_write(cursor)?
            && usize::from(first) > self.locals.len()
            && let Some((&top, _)) = self.pending.range(..first).next_back()
        {
            self.promote(top)?;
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
                _ => return Err(Error::new("unexpected assignment opcode")),
            });
        }
        self.statement(Statement::Assign { targets, values })?;
        Ok(Some(cursor))
    }

    pub(super) fn jump_chain_contains(&mut self, mut start: usize, target: usize) -> Result<bool> {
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

    pub(super) fn is_loop_exit(&mut self, pc: usize) -> Result<bool> {
        if let Some(exit) = self.loop_exit
            && let Ok(target) = self.jump_target(pc)
        {
            self.jump_chain_contains(exit, target)
        } else {
            Ok(false)
        }
    }

    pub(super) fn jump_target(&self, pc: usize) -> Result<usize> {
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

    fn preserve_join_local(
        &mut self,
        pc: usize,
        width: usize,
        false_start: usize,
        end: usize,
    ) -> Result<()> {
        // A local tested once can be overwritten in both arms and then read
        // after their join. Its incoming definition has just one use, so the
        // ordinary pending-use heuristic cannot distinguish it from a test
        // temporary. Preserve the identity before consuming the condition.
        if false_start >= 2
            && self.analysis.code[false_start - 1].op == Op::Jump
            && !self.analysis.code[false_start - 2].is_test()
        {
            let join = self.jump_target(false_start - 1)?;
            if join > false_start
                && join <= end
                && let Some(register) = self.first_write(pc + width)?
                && self.first_write(false_start)? == Some(register)
                && self.analysis.reads[pc].contains(&register)
                && self.pending.contains_key(&register)
            {
                let mut cursor = join;
                while cursor < end {
                    self.charge(1)?;
                    let i = self.analysis.code[cursor];
                    if self.analysis.reads[cursor].contains(&register) {
                        self.promote(register)?;
                        break;
                    }
                    if self.analysis.writes[cursor].contains(&register)
                        || i.is_test()
                        || matches!(
                            i.op,
                            Op::Jump
                                | Op::Return
                                | Op::TailCall
                                | Op::Close
                                | Op::ForPrep
                                | Op::ForLoop
                                | Op::TForLoop
                        )
                    {
                        break;
                    }
                    cursor = self.analysis.next(cursor);
                }
            }
        }
        Ok(())
    }

    pub(super) fn conditional(&mut self, pc: usize, end: usize, depth: usize) -> Result<usize> {
        self.charge(1)?;
        let width = if self.analysis.code[pc].op == Op::Jump {
            1
        } else {
            2
        };
        let target = self.jump_target(pc + width - 1)?;
        let false_start = self.condition_target(end, target)?;
        // `condition or true` can jump straight into its own then arm.
        // Find its escape without treating nested loop breaks as arm exits.
        if width == 2 && false_start == pc + 2 {
            let mut q = pc + 2;
            while q < end {
                self.charge(1)?;
                if self.analysis.code[q].op == Op::Jump
                    && let Some(loop_test) = self.generic_target(q)
                {
                    if loop_test + 1 >= end {
                        break;
                    }
                    q = self.analysis.next(loop_test + 1);
                    continue;
                }
                if self.analysis.code[q].op == Op::ForPrep {
                    let target =
                        usize::try_from(q as i64 + 1 + i64::from(self.analysis.code[q].sbx))
                            .map_err(|_| Error::new("negative FORPREP target"))?;
                    if target <= q || target >= end {
                        break;
                    }
                    q = self.analysis.next(target);
                    continue;
                }
                if self.analysis.code[q].op == Op::Jump
                    && !self.analysis.code[q - 1].is_test()
                    && self.jump_target(q)? > q + 1
                    && self.jump_target(q)? <= end
                    && !self.analysis.predecessors[q + 1]
                        .iter()
                        .any(|&pred| pred < q && pred > 0 && self.analysis.code[pred - 1].is_test())
                {
                    let after = self.jump_target(q)?;
                    let condition = Expr::Binary(
                        Binary::Or,
                        Box::new(negate(self.condition_expr(pc)?)),
                        Box::new(Expr::Bool(true)),
                    );
                    self.promote_all()?;
                    let then_body = self.branch(pc + 2, q, depth)?;
                    let else_body = self.branch(q + 1, after, depth)?;
                    self.statements.push(Statement::If {
                        condition,
                        then_body,
                        else_body: Some(else_body),
                    });
                    return Ok(after);
                }
                q = self.analysis.next(q);
            }
        }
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
            if let Some(next) = self.break_condition(pc, end, depth)? {
                return Ok(next);
            }
            return Err(Error::new("non-forward conditional is not implemented"));
        }
        self.preserve_join_local(pc, width, false_start, end)?;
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
        let then_first = self.first_write(pc + width)?;
        let else_first = if false_start < end || then_first.is_none() {
            self.first_write(false_start)?
        } else {
            None
        };
        let first = then_first.into_iter().chain(else_first).max();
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
                    && !self.analysis.predecessors[next + 1].iter().any(|&pred| {
                        pred < next && pred > 0 && self.analysis.code[pred - 1].is_test()
                    })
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
        // An arm's escape may be threaded through the next statement's
        // constant short-circuit prefix, directly to its LOADBOOL label.
        // Keep that next value expression outside both lexical arm scopes.
        if has_else
            && after > 0
            && after < self.analysis.code.len()
            && self.analysis.code[after].op == Op::LoadBool
            && self.analysis.code[after - 1].op == Op::LoadBool
            && self.analysis.code[after - 1].c == 1
            && self.analysis.code[after - 1].a == self.analysis.code[after].a
        {
            let result = self.analysis.code[after].a;
            for q in false_start..after.saturating_sub(1) {
                self.charge(1)?;
                if self.analysis.code[q].op == Op::Jump
                    && (q == 0 || !self.analysis.code[q - 1].is_test())
                    && self.jump_target(q)? == after
                    && self.analysis.writes[q + 1].contains(&result)
                {
                    after = q;
                    break;
                }
            }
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

    pub(super) fn break_condition(
        &mut self,
        pc: usize,
        end: usize,
        depth: usize,
    ) -> Result<Option<usize>> {
        let Some(exit) = self.loop_exit else {
            return Ok(None);
        };
        if !self.analysis.code[pc].is_test() || !self.is_loop_exit(pc + 1)? {
            return Ok(None);
        }
        // Declarations needed by the first test belong before the break's
        // condition graph. Snapshot after preparation so a reused local does
        // not look like an intervening statement inside that graph.
        self.prepare(pc, None)?;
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
                grouped: false,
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
                materialized: false,
            });
            let next = test + 2;
            let explicit_break = next < end && self.is_loop_exit(next)?;
            let else_start = if explicit_break
                && next + 2 < end
                && self.analysis.code[next + 1].op == Op::Jump
                && self.jump_target(next + 1)? == end
                && target == next + 2
            {
                Some(target)
            } else {
                None
            };
            let continuation = else_start.unwrap_or(next + usize::from(explicit_break));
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
                    candidates.push((condition, continuation, self.save()?, else_start));
                }
            }
            if explicit_break {
                break;
            }
            start = next;
        }
        self.restore(initial);
        if let Some((condition, continuation, state, else_start)) = candidates.pop() {
            self.restore(state);
            self.promote_all()?;
            let else_body = if let Some(start) = else_start {
                Some(self.branch(start, end, depth + 1)?)
            } else {
                None
            };
            self.statements.push(Statement::If {
                condition,
                then_body: vec![Statement::Break],
                else_body,
            });
            Ok(Some(if else_start.is_some() {
                end
            } else {
                continuation
            }))
        } else {
            Ok(None)
        }
    }

    pub(super) fn implicit_scope_end(&mut self, pc: usize) -> Result<()> {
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
        if self.analysis.code[pc].op == Op::NewTable {
            self.wrap_local_scope(base);
            return Ok(());
        }
        let mut cursor = self.analysis.next(pc);
        while cursor < self.block_end {
            self.charge(1)?;
            let instruction = self.analysis.code[cursor];
            if self.analysis.reads[cursor].contains(&register) {
                if matches!(instruction.op, Op::Call | Op::TailCall) && instruction.a == register {
                    self.wrap_local_scope(base);
                } else if matches!(instruction.op, Op::GetField | Op::GetTable | Op::SelfOp)
                    && instruction.a == register
                    && instruction.b == register
                {
                    // An indexed/method callee can reuse the register through
                    // several producers before CALL proves the old scope ended.
                    cursor = self.analysis.next(cursor);
                    continue;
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

    // Close a lexical suffix consistently for explicit CLOSE and inferred ends.
    fn wrap_local_scope(&mut self, base: usize) -> bool {
        let Some(index) = self
            .declarations
            .iter()
            .filter(|(id, _)| usize::from(self.context.variables[*id].register) >= base)
            .map(|(_, at)| *at)
            .min()
        else {
            return false;
        };
        let body = self.statements.split_off(index);
        self.statements.push(Statement::Do(body));
        self.locals.truncate(base);
        self.declarations.retain(|(id, at)| {
            usize::from(self.context.variables[*id].register) < base && *at < index
        });
        true
    }

    pub(super) fn exec_close(&mut self, pc: usize) -> Result<()> {
        let i = self.analysis.code[pc];
        self.promote_all()?;
        let base = usize::from(i.a);
        if base < self.local_start || base > self.locals.len() {
            return Err(Error::new(
                "CLOSE falls outside active non-parameter locals",
            ));
        }
        if !self.wrap_local_scope(base) {
            return Err(Error::new("CLOSE has no matching local declaration"));
        }

        Ok(())
    }
}
