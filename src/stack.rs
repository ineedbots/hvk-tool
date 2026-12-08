//! Recursive source processing needs more than Windows' default 1 MiB stack.
//! Depth/work limits still bound recursion; stack reservation is not a limit.
use crate::{Error, Result};
use std::cell::Cell;

thread_local! {
    static ON_WORKER: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn run<T: Send>(f: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    if ON_WORKER.get() {
        return f();
    }
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("hvk-source".into())
            .stack_size(16 * 1024 * 1024)
            .spawn_scoped(scope, || {
                ON_WORKER.set(true);
                f()
            })
            .map_err(|e| Error::new(format!("cannot create source-processing thread: {e}")))?;
        match worker.join() {
            Ok(result) => result,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}
