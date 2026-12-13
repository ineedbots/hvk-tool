//! Instruction dispatch; performs shared scope/table preparation before handlers.
use super::*;

impl Engine<'_, '_> {
    pub(super) fn exec(&mut self, pc: usize) -> Result<usize> {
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
                // Direct literals and indexed RHSs can target the assigned local.
                // An explicit MOVE from such a temporary therefore retains
                // a separate local declaration instead of retargeting its load.
                if usize::from(i.a) < self.locals.len()
                    && self.pending.get(&i.b).is_some_and(|p| {
                        matches!(
                            p.expression,
                            Expr::Index(..)
                                | Expr::Nil
                                | Expr::Bool(_)
                                | Expr::Number(_)
                                | Expr::String(_)
                                | Expr::LightUserData(_)
                                | Expr::Ui64(_)
                                | Expr::XHash(_)
                                | Expr::HashName(_)
                        )
                    })
                {
                    self.promote(i.b)?;
                }
                self.prepare(pc, Some(i.a))?;
                let v = self.take(i.b)?;
                let start = v.start(pc);
                let alias = !self.value_mode
                    && usize::from(i.a) == self.locals.len()
                    && matches!(v.expression, Expr::Local(_) | Expr::Upvalue(_))
                    && self.analysis.code.get(next).is_some_and(|store| {
                        (matches!(
                            store.op,
                            Add | Sub
                                | Mul
                                | Div
                                | Mod
                                | Pow
                                | ShiftLeft
                                | ShiftRight
                                | BitwiseAnd
                                | BitwiseOr
                        ) && store.a == i.a
                            && (store.b == i.a || store.c == i.a))
                            || (matches!(store.op, SetField | SetTable)
                                && store.a == i.a
                                && self.analysis.code.get(self.analysis.next(next)).is_none_or(
                                    |after| {
                                        !matches!(
                                            after.op,
                                            Move | SetField | SetTable | SetGlobal | SetUpvalue
                                        )
                                    },
                                ))
                    });
                self.push(i.a, v.expression, pc, start, false, false)?;
                if alias && self.pending.contains_key(&i.a) {
                    self.promote(i.a)?;
                }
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
            GetField | GetTable => self.exec_index(pc)?,
            SetGlobal => {
                self.prepare(pc, None)?;
                let v = self.take(i.a)?;
                self.assign(Expr::Global(self.name(i.bx)?), v.expression)?;
            }
            SetField | SetTable => {
                if self.exec_table_store(pc)? {
                    return Ok(next);
                }
            }
            Add | Sub | Mul | Div | Mod | Pow | ShiftLeft | ShiftRight | BitwiseAnd | BitwiseOr => {
                self.exec_binary(pc)?;
            }
            Unm | Not | Len => self.exec_unary(pc)?,
            Concat => self.exec_concat(pc)?,
            SelfOp => self.exec_self(pc)?,
            Call | TailCall => return self.call(pc, i.op == TailCall),
            Closure => return self.closure(pc),
            Close => self.exec_close(pc)?,
            NewTable => self.exec_new_table(pc)?,
            SetList => self.exec_set_list(pc)?,
            Vararg => return self.exec_vararg(pc),
            Return => self.exec_return(pc)?,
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
}
