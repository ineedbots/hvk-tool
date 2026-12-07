//! Constructor fields, list batches and constructor lifetime recovery.
use super::*;

impl Engine<'_, '_> {
    pub(super) fn table_item(&mut self, register: u16, item: TableItem) -> Result<()> {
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

    pub(super) fn close_table(&mut self, register: u16, decide: bool) -> Result<()> {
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

    /// Return true when the store was absorbed into a constructor, so dispatch
    /// skips the ordinary parallel-assignment follow-up for this instruction.
    pub(super) fn exec_table_store(&mut self, pc: usize) -> Result<bool> {
        use Op::*;
        let i = self.analysis.code[pc];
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
            let table = self
                .tables
                .get_mut(&i.a)
                .ok_or_else(|| Error::new("table constructor closed during operand recovery"))?;
            table.hashes += 1;
            table.absorbed += 1;
            return Ok(true);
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

        Ok(false)
    }

    pub(super) fn exec_new_table(&mut self, pc: usize) -> Result<()> {
        let i = self.analysis.code[pc];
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

        Ok(())
    }

    pub(super) fn exec_set_list(&mut self, pc: usize) -> Result<()> {
        let i = self.analysis.code[pc];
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

        Ok(())
    }
}

pub(super) fn fb2int(value: u16) -> u64 {
    let exponent = (value >> 3) & 31;
    if exponent == 0 {
        u64::from(value)
    } else {
        u64::from((value & 7) + 8) << (exponent - 1)
    }
}
