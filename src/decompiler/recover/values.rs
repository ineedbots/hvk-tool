//! Pending values, local identities, assignments and expression operations.
use super::*;

impl Engine<'_, '_> {
    pub(super) fn charge(&mut self, n: usize) -> Result<()> {
        self.context.work = self
            .context
            .work
            .checked_sub(n)
            .ok_or_else(|| Error::new("source recovery work limit exceeded"))?;
        Ok(())
    }

    pub(super) fn constant(&self, index: u32) -> Result<Expr> {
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
                Constant::LightUserData(value) => Expr::LightUserData(*value),
                Constant::Ui64(value) => Expr::Ui64(*value),
                Constant::XHash(value) => Expr::XHash(*value),
                Constant::String(Some(bytes)) => Expr::String(bytes[..bytes.len() - 1].to_vec()),
                _ => {
                    return Err(Error::new(
                        "constant kind has no supported exact Lua expression",
                    ));
                }
            },
        )
    }

    pub(super) fn name(&self, index: u32) -> Result<String> {
        let Expr::String(bytes) = self.constant(index)? else {
            return Err(Error::new("name is not a string"));
        };
        if !crate::decompiler::writer::is_identifier(&bytes) {
            return Err(Error::new("name is not a Lua identifier"));
        }
        String::from_utf8(bytes).map_err(|_| Error::new("invalid UTF-8 in recovered identifier"))
    }

    pub(super) fn is_named(&self, function: &Function) -> bool {
        self.context.hashes[&function.id] != self.context.anon_hash
    }

    pub(super) fn constraint(&mut self, variable: VariableId, suffix: String, target: u32) {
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

    pub(super) fn assign(&mut self, mut target: Expr, value: Expr) -> Result<()> {
        if let Expr::Function(function) = &value
            && self.is_named(function)
        {
            let hash = self.context.hashes[&function.id];
            self.resolve_hash_function_target(&mut target, hash)?;
            let mut parts = vec![];
            let mut head = &target;
            while let Expr::Index(object, key) = head {
                let (key, hashed) = match key.as_ref() {
                    Expr::String(key) => (key, false),
                    Expr::HashName(key) => (key, true),
                    _ => return Err(Error::new("named function has a non-name target")),
                };
                if !(if hashed {
                    crate::decompiler::writer::is_hash_identifier(key)
                } else {
                    crate::decompiler::writer::is_identifier(key)
                }) {
                    return Err(Error::new(
                        "named function target is not an identifier path",
                    ));
                }
                parts.push(format!(
                    "{}{}",
                    if hashed { "@" } else { "" },
                    String::from_utf8(key.clone())
                        .map_err(|_| Error::new("invalid UTF-8 in recovered identifier"))?
                ));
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
                if names::named_hash(
                    &self.context.identity,
                    &format!("{name}{dotted}"),
                    self.context.target,
                ) != hash
                {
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
                        || names::named_hash(
                            &self.context.identity,
                            &format!("{name}{suffix}"),
                            self.context.target,
                        ) != hash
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
                    .entry(variable.ok_or_else(|| Error::new("missing function binding"))?)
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

    pub(super) fn local(&mut self, register: u16) -> Result<VariableId> {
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

    pub(super) fn new_variable(
        &mut self,
        mut name: String,
        register: u16,
        fixed: bool,
    ) -> Result<VariableId> {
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

    pub(super) fn insert(&mut self, index: usize, statement: Statement) {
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

    pub(super) fn promote(&mut self, upto: u16) -> Result<()> {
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
                return Err(Error::new(format!(
                    "{}: local register gap or overlapping pending value (R{register}, next local R{})",
                    self.analysis.path,
                    self.locals.len()
                )));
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

    pub(super) fn promote_all(&mut self) -> Result<()> {
        if let Some((&top, _)) = self.pending.last_key_value() {
            self.promote(top)?;
        }
        Ok(())
    }

    pub(super) fn take(&mut self, register: u16) -> Result<Value> {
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

    pub(super) fn rk(&mut self, value: u16) -> Result<Value> {
        if Instruction::is_constant(value) {
            Ok(Value {
                expression: self.constant((value & 255).into())?,
                pending: None,
            })
        } else {
            self.take(value)
        }
    }

    pub(super) fn push(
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

    pub(super) fn statement(&mut self, statement: Statement) -> Result<()> {
        let tables: Vec<_> = self.tables.keys().copied().collect();
        for r in tables {
            self.close_table(r, true)?;
        }
        self.promote_all()?;
        self.statements.push(statement);
        Ok(())
    }

    pub(super) fn first_write(&mut self, from: usize) -> Result<Option<u16>> {
        self.first_write_before(from, self.analysis.code.len())
    }

    pub(super) fn first_write_before(&mut self, from: usize, end: usize) -> Result<Option<u16>> {
        for pc in from..end {
            self.charge(1)?;
            let i = self.analysis.code[pc];
            // A method name outside RK's constant window is loaded above the
            // SELF pair before SELF writes its lower call base. That scratch
            // register does not mark the next statement's local-variable floor.
            if i.op == Op::LoadK
                && self.analysis.use_count(pc, i.a) == 1
                && self
                    .analysis
                    .code
                    .get(self.analysis.next(pc))
                    .is_some_and(|next| next.op == Op::SelfOp && next.c == i.a && next.a < i.a)
            {
                continue;
            }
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

    pub(super) fn prepare(&mut self, pc: usize, dest: Option<u16>) -> Result<()> {
        let i = self.analysis.code[pc];
        // Lua evaluates an index's object before its key, and assignment
        // addresses before the RHS. Earlier pending computations on the right
        // of that order must remain declarations rather than being moved.
        let order: Vec<u16> = match i.op {
            Op::GetTable
            | Op::Eq
            | Op::Add
            | Op::Sub
            | Op::Mul
            | Op::Div
            | Op::Mod
            | Op::Pow
            | Op::ShiftLeft
            | Op::ShiftRight
            | Op::BitwiseAnd
            | Op::BitwiseOr => vec![i.b, i.c],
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
        let next = self.analysis.next(pc);
        let first = if statement_end
            && next < self.block_end
            && !self
                .analysis
                .code
                .get(next)
                .is_some_and(|i| matches!(i.op, Op::Return | Op::TailCall))
        {
            self.first_write(next)?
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
                Expr::Nil
                    | Expr::Bool(_)
                    | Expr::Number(_)
                    | Expr::LightUserData(_)
                    | Expr::Ui64(_)
                    | Expr::XHash(_)
                    | Expr::String(_)
            ) && self.prototype.constants.len() <= 256;
            let fold_risk = match i.op {
                Op::Add
                | Op::Sub
                | Op::Mul
                | Op::Div
                | Op::Mod
                | Op::Pow
                | Op::ShiftLeft
                | Op::ShiftRight
                | Op::BitwiseAnd
                | Op::BitwiseOr => constant,
                Op::SetField => r == i.c && constant,
                Op::SetTable => r != i.a && (r == i.b || r == i.c) && constant,
                Op::GetTable | Op::SelfOp => r == i.c && constant,
                Op::Unm => matches!(p.expression, Expr::Number(_)),
                Op::Not => {
                    constant
                        || (!self.value_mode && matches!(p.expression, Expr::Unary(Unary::Not, _)))
                }
                Op::Test => {
                    !self.value_mode
                        && (constant
                            || (pc > 0
                                && self.analysis.code[pc - 1].op == Op::LoadBool
                                && self.analysis.code[pc - 1].a == r)
                            || matches!(
                                p.expression,
                                Expr::Binary(
                                    Binary::Eq
                                        | Binary::And
                                        | Binary::Or
                                        | Binary::Ne
                                        | Binary::Lt
                                        | Binary::Le
                                        | Binary::Gt
                                        | Binary::Ge,
                                    ..
                                )
                            ))
                }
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

    fn assignment_aliases(&mut self, start: usize) -> Result<(usize, BTreeMap<VariableId, Expr>)> {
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
                Expr::Local(_)
                    | Expr::Nil
                    | Expr::Bool(_)
                    | Expr::Number(_)
                    | Expr::LightUserData(_)
                    | Expr::Ui64(_)
                    | Expr::XHash(_)
                    | Expr::String(_)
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
        Ok((declarations, aliases))
    }

    pub(super) fn parallel_assignment(&mut self, next: usize) -> Result<()> {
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
        let (declarations, aliases) = self.assignment_aliases(start)?;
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
            return Err(Error::new("expected assignment during snapshot recovery"));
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
                return Err(Error::new("expected assignment during snapshot recovery"));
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

    pub(super) fn group(&mut self, base: u16, count: u16, expression: Expr) -> Result<()> {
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

    pub(super) fn exec_index(&mut self, pc: usize) -> Result<()> {
        use Op::*;
        let i = self.analysis.code[pc];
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

        Ok(())
    }

    pub(super) fn exec_binary(&mut self, pc: usize) -> Result<()> {
        use Op::*;
        let i = self.analysis.code[pc];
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
            ShiftLeft => Binary::ShiftLeft,
            ShiftRight => Binary::ShiftRight,
            BitwiseAnd => Binary::BitwiseAnd,
            BitwiseOr => Binary::BitwiseOr,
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

        Ok(())
    }

    pub(super) fn exec_unary(&mut self, pc: usize) -> Result<()> {
        use Op::*;
        let i = self.analysis.code[pc];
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

        Ok(())
    }

    pub(super) fn exec_concat(&mut self, pc: usize) -> Result<()> {
        let i = self.analysis.code[pc];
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

        Ok(())
    }

    pub(super) fn exec_vararg(&mut self, pc: usize) -> Result<usize> {
        use Op::*;
        let i = self.analysis.code[pc];
        let next = self.analysis.next(pc);
        match i.b {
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
        };
        Ok(next)
    }

    pub(super) fn exec_return(&mut self, pc: usize) -> Result<()> {
        let i = self.analysis.code[pc];
        if i.b == 2
            && self.pending.get(&i.a).is_some_and(|p| {
                matches!(p.expression, Expr::Local(_)) && self.analysis.code[p.start].op == Op::Move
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

        Ok(())
    }
}

pub(super) fn snapshot_expression(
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
        | Expr::LightUserData(_)
        | Expr::Ui64(_)
        | Expr::XHash(_)
        | Expr::String(_)
        | Expr::Upvalue(_)
        | Expr::Global(_) => expression.clone(),
        _ => return None,
    })
}

pub(super) fn instruction_constants(i: Instruction) -> Vec<u32> {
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
        SetTable | Add | Sub | Mul | Div | Mod | Pow | ShiftLeft | ShiftRight | BitwiseAnd
        | BitwiseOr | Eq | Lt | Le => [i.b, i.c]
            .into_iter()
            .filter(|&r| r >= 256)
            .map(|r| u32::from(r - 256))
            .collect(),
        _ => vec![],
    }
}

pub(super) fn expression_depth(e: &Expr, depth: usize) -> Result<()> {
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
