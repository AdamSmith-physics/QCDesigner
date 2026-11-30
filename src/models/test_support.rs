use crate::utils::GateId;
use std::sync::{Mutex, MutexGuard};

// GateId allocation is process-global; tests that place gates hold this lock so
// the ID-consumption test is not disturbed by parallel tests.
static ID_LOCK: Mutex<()> = Mutex::new(());

pub fn lock_ids() -> MutexGuard<'static, ()> {
    ID_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn raw(id: GateId) -> u64 {
    format!("{id:?}")
        .trim_start_matches("GateId(")
        .trim_end_matches(')')
        .parse()
        .unwrap()
}
