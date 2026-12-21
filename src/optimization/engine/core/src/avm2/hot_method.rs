//! Specialize short, verified AVM2 methods without changing the interpreter fallback.

use super::activation::Activation;
use super::error::Error;
use super::method::Method;
use super::object::TObject;
use super::op::Op;
use super::scope::Scope;
use super::value::Value;
use fnv::FnvHasher;
use std::cell::Cell;
use std::hash::Hasher;
use std::sync::OnceLock;

#[cfg(all(windows, target_arch = "x86_64"))]
mod native_int;
#[cfg(all(windows, target_arch = "x86_64"))]
pub(crate) use native_int::is_emitted_leaf;

const HOT_CALLS: u8 = 8;

#[derive(Clone, Copy, Default)]
pub struct HotMethodStats {
    pub enabled: bool,
    pub eligible_methods: u64,
    pub promoted_methods: u64,
    pub jit_compilations: u64,
    pub cached_kernel_hits: u64,
    pub jit_entries: u64,
    pub getter_entries: u64,
    pub guard_fallbacks: u64,
    pub compile_fallbacks: u64,
    pub warm_hints_used: u64,
}

// The game and its diagnostics run on the same player thread. Avoid atomic
// increments and avoid sharing executable mappings between player threads.
thread_local! {
    static STATS: Cell<HotMethodStats> = Cell::new(HotMethodStats::default());
}

fn enabled() -> bool {
    static OVERRIDE: OnceLock<Option<bool>> = OnceLock::new();
    OVERRIDE
        .get_or_init(|| std::env::var_os("AOLA_AVM2_HOT_METHODS").map(|v| v == "1"))
        .unwrap_or_else(crate::avm2_hot_cache::host_initialized)
}

pub fn hot_method_stats() -> HotMethodStats {
    HotMethodStats {
        enabled: enabled(),
        ..STATS.get()
    }
}

enum Body {
    Slot {
        local: u32,
        slot: usize,
    },
    #[cfg(all(windows, target_arch = "x86_64"))]
    Integer(native_int::IntegerBody),
}

pub(super) struct HotMethod {
    body: Body,
    push_receiver_scope: bool,
    key: u64,
    hinted: bool,
    remaining: Cell<u8>,
}

impl HotMethod {
    pub(super) fn recognize(method: Method<'_>, code: &[Op<'_>]) -> Option<Box<Self>> {
        if code.len() > 36 || !enabled() {
            return None;
        }
        let [operations @ .., Op::ReturnValue { .. }] = code else {
            return None;
        };
        let (operations, push_receiver_scope) = match operations {
            [Op::GetLocal { index: 0 }, Op::PushScope { .. }, rest @ ..] => (rest, true),
            rest => (rest, false),
        };
        let mut key = FnvHasher::default();
        key.write(&method.abc_method_index().to_le_bytes());
        key.write(&[u8::from(push_receiver_scope)]);
        let body = match operations {
            [Op::GetLocal { index: local }, Op::GetSlot { index: slot }] => {
                key.write(b"getslot");
                key.write(&local.to_le_bytes());
                key.write(&(*slot as u64).to_le_bytes());
                Body::Slot {
                    local: *local,
                    slot: *slot,
                }
            }
            #[cfg(all(windows, target_arch = "x86_64"))]
            other => {
                let body = native_int::IntegerBody::recognize(other)?;
                body.profile_key(&mut key);
                Body::Integer(body)
            }
            #[cfg(not(all(windows, target_arch = "x86_64")))]
            _ => return None,
        };
        let key = key.finish();
        let warm = crate::avm2_hot_cache::was_hot(key);
        STATS.update(|mut s| {
            s.eligible_methods += 1;
            s
        });
        Some(Box::new(Self {
            body,
            push_receiver_scope,
            key,
            hinted: warm,
            remaining: Cell::new(if warm { 1 } else { HOT_CALLS }),
        }))
    }

    #[inline]
    pub(super) fn execute<'gc>(
        &self,
        activation: &mut Activation<'_, 'gc>,
        code: &[Op<'gc>],
    ) -> Option<Result<Value<'gc>, Error<'gc>>> {
        let remaining = self.remaining.get();
        if remaining > 1 {
            if remaining != u8::MAX {
                self.remaining.set(remaining - 1);
            }
            return None;
        }

        // Never mutate the operand or scope stack until every bailout guard
        // has passed. A null receiver must raise the original interpreter error.
        let scope = if self.push_receiver_scope {
            let receiver = activation.local_register(0);
            if matches!(receiver, Value::Null | Value::Undefined) {
                return self.guard_fallback();
            }
            Some(Scope::new(receiver))
        } else {
            None
        };
        let value = match &self.body {
            Body::Slot { local, slot } => {
                let Value::Object(receiver) = activation.local_register(*local) else {
                    return self.guard_fallback();
                };
                STATS.update(|mut s| {
                    s.getter_entries += 1;
                    s
                });
                receiver.get_slot(*slot)
            }
            #[cfg(all(windows, target_arch = "x86_64"))]
            Body::Integer(body) => {
                let result = match body.apply(remaining == 1, |i| activation.local_register(i)) {
                    Ok(result) => result,
                    Err(native_int::Fallback::Value) => return self.guard_fallback(),
                    Err(reason) => {
                        self.remaining.set(match reason {
                            native_int::Fallback::PoolFull => 128,
                            native_int::Fallback::CannotMap => u8::MAX,
                            native_int::Fallback::Value => unreachable!(),
                        });
                        STATS.update(|mut s| {
                            s.compile_fallbacks += 1;
                            s
                        });
                        return None;
                    }
                };
                STATS.update(|mut s| {
                    s.jit_entries += 1;
                    s
                });
                Value::Integer(result)
            }
        };
        if remaining == 1 {
            self.remaining.set(0);
            crate::avm2_hot_cache::record_hot(self.key);
            STATS.update(|mut s| {
                s.promoted_methods += 1;
                s.warm_hints_used += u64::from(self.hinted);
                s
            });
        }
        if let Some(scope) = scope {
            activation.push_scope(scope);
        }
        let Some(Op::ReturnValue { return_type }) = code.last() else {
            unreachable!()
        };
        Some(match return_type {
            Some(class) => value.coerce_to_type(activation, *class),
            None => Ok(value),
        })
    }

    fn guard_fallback<T>(&self) -> Option<T> {
        if self.remaining.get() == 1 {
            // Recheck cold candidates periodically when argument types vary.
            self.remaining.set(HOT_CALLS);
        }
        STATS.update(|mut s| {
            s.guard_fallbacks += 1;
            s
        });
        None
    }
}
