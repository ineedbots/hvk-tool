//! Speculative recovery snapshots; restoration preserves the consumed work budget.
//! Snapshots deliberately retain full clones: branches may rewrite existing
//! expressions, declarations and name constraints as well as append new entries.
use super::*;

impl Engine<'_, '_> {
    pub(super) fn save(&mut self) -> Result<RecoveryState> {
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

    pub(super) fn restore(&mut self, state: RecoveryState) {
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
}
