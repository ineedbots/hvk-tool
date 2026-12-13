//! Calls, closures, method-name constraints and final method resolution.
use super::*;

impl Engine<'_, '_> {
    pub(super) fn call(&mut self, pc: usize, tail: bool) -> Result<usize> {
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
                            _ => return Err(Error::new("unexpected method assignment opcode")),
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

    pub(super) fn closure(&mut self, pc: usize) -> Result<usize> {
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

    pub(super) fn exec_self(&mut self, pc: usize) -> Result<()> {
        let i = self.analysis.code[pc];
        self.prepare(pc, Some(i.a))?;
        let key = self.rk(i.c)?;
        let key = match key.expression {
            Expr::String(key) if crate::decompiler::writer::is_identifier(&key) => key,
            Expr::XHash(hash) => {
                let name = self
                    .context
                    .hash_names
                    .get(&hash)
                    .ok_or_else(|| Error::new("SELF hash key has no verified name preimage"))?;
                [b"@".as_slice(), name].concat()
            }
            _ => return Err(Error::new("SELF key is not an identifier")),
        };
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
            method: Some(
                String::from_utf8(key)
                    .map_err(|_| Error::new("invalid UTF-8 in recovered identifier"))?,
            ),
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

        Ok(())
    }
}

pub(super) fn resolve_method_expression(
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

pub(super) fn resolve_method_statements(
    block: &mut Block,
    context: &mut Context,
    depth: usize,
) -> Result<()> {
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
                        let (key, hashed) = match &**key {
                            Expr::String(key) => (key, false),
                            Expr::HashName(key) => (key, true),
                            _ => break,
                        };
                        parts.push(format!(
                            "{}{}",
                            if hashed { "@" } else { "" },
                            String::from_utf8(key.clone())
                                .map_err(|_| Error::new("invalid function field name"))?
                        ));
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
                        if names::named_hash(&context.identity, &dotted, context.target) != hash {
                            let (parent, last) = dotted
                                .rsplit_once('.')
                                .ok_or_else(|| Error::new("missing method separator"))?;
                            if names::named_hash(
                                &context.identity,
                                &format!("{parent}:{last}"),
                                context.target,
                            ) == hash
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
