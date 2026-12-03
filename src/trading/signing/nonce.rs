use crate::trading::actions::orders::validation::invalid;
use crate::{Address, Result};

use std::collections::HashMap;
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Default)]
pub struct Nonce(Arc<AtomicU64>);

impl Nonce {
    /// Create a session-scoped counter for one signer. Share its clones across all
    /// concurrent writers for that address and pass the values to the explicit-nonce APIs.
    /// Dropping the last clone releases the counter without a process-global entry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reuse one counter for each signing address within the process.
    pub fn for_signer(address: Address) -> Self {
        static NONCES: OnceLock<Mutex<HashMap<Address, Arc<AtomicU64>>>> = OnceLock::new();
        let mut nonces = NONCES
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        Self(nonces.entry(address).or_default().clone())
    }

    pub fn next(&self) -> Result<u64> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| invalid("system clock is before Unix epoch"))?;
        let now = u64::try_from(now.as_millis())
            .map_err(|_| invalid("system clock exceeds nonce range"))?;
        let mut previous = self.0.load(Ordering::Relaxed);
        loop {
            let next = previous
                .checked_add(1)
                .ok_or_else(|| invalid("nonce range exhausted"))?
                .max(now);
            match self
                .0
                .compare_exchange_weak(previous, next, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return Ok(next),
                Err(actual) => previous = actual,
            }
        }
    }
}
