//! Windows x64 leaf kernels for verified straight-line integer expressions.
//! Only EAX, ECX and EDX are used. No kernel reads memory or branches.

use super::{Op, STATS, Value};
use crate::avm2_hot_cache::NativePage;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::hash::Hasher;
use std::rc::Rc;

const MAX_KERNELS: usize = 256;
thread_local! {
    // Bound all live mappings to 256 committed pages (~1 MiB) on the player
    // thread. A full pool can still serve existing instruction shapes.
    static KERNELS: RefCell<HashMap<Vec<u8>, Rc<Entry>>> = RefCell::default();
}

#[derive(Clone, Copy)]
enum Operand {
    Reg(u8),
    Imm(i32),
}

#[derive(Debug, PartialEq)]
pub(super) enum Fallback {
    Value,
    PoolFull,
    CannotMap,
}

enum Entry {
    Owned(NativePage),
    Warm(extern "win64" fn(i32, i32) -> i32),
}

pub(super) struct IntegerBody {
    locals: [Option<u32>; 2],
    code: Vec<u8>,
    kernel: OnceCell<Rc<Entry>>,
}

impl IntegerBody {
    pub(super) fn recognize(ops: &[Op<'_>]) -> Option<Self> {
        // RPN limited to a single accumulator: source, source, binary op,
        // [source, binary op]... No calls, stack spills or AVM object access.
        let (first, pairs) = ops.split_first()?;
        if pairs.is_empty() || pairs.len() % 2 != 0 || ops.len() > 31 {
            return None;
        }
        // Reject unrelated bodies before allocating.
        if !matches!(
            first,
            Op::GetLocal { .. } | Op::PushInt { .. } | Op::PushUint { .. }
        ) || !pairs.chunks_exact(2).all(|pair| {
            matches!(
                pair[1],
                Op::AddI | Op::SubtractI | Op::MultiplyI | Op::BitAnd | Op::BitOr | Op::BitXor
            )
        }) {
            return None;
        }
        let mut locals = [None; 2];
        let mut operand = |op: &Op<'_>| match op {
            Op::PushInt { value } => Some(Operand::Imm(*value)),
            Op::PushUint { value } => Some(Operand::Imm(*value as i32)),
            Op::GetLocal { index } => {
                let register = locals
                    .iter()
                    .position(|x| *x == Some(*index))
                    .or_else(|| locals.iter().position(Option::is_none))?;
                locals[register] = Some(*index);
                // win64 integer arguments arrive in ECX and EDX.
                Some(Operand::Reg(register as u8 + 1))
            }
            _ => None,
        };

        // ENDBR64 also permits entry under indirect-branch tracking.
        let mut code = vec![0xf3, 0x0f, 0x1e, 0xfa];
        match operand(first)? {
            Operand::Reg(reg) => code.extend([0x8b, 0xc0 | reg]),
            Operand::Imm(n) => {
                code.push(0xb8);
                code.extend(n.to_le_bytes());
            }
        }
        for pair in pairs.chunks_exact(2) {
            let rhs = operand(&pair[0])?;
            if matches!(pair[1], Op::MultiplyI) {
                match rhs {
                    Operand::Reg(reg) => code.extend([0x0f, 0xaf, 0xc0 | reg]),
                    Operand::Imm(n) => {
                        code.extend([0x69, 0xc0]);
                        code.extend(n.to_le_bytes());
                    }
                }
            } else {
                let (reg_op, imm_op) = match pair[1] {
                    Op::AddI => (0x03, 0x05),
                    Op::SubtractI => (0x2b, 0x2d),
                    Op::BitAnd => (0x23, 0x25),
                    Op::BitOr => (0x0b, 0x0d),
                    Op::BitXor => (0x33, 0x35),
                    _ => unreachable!(),
                };
                match rhs {
                    Operand::Reg(reg) => code.extend([reg_op, 0xc0 | reg]),
                    Operand::Imm(n) => {
                        code.push(imm_op);
                        code.extend(n.to_le_bytes());
                    }
                }
            }
        }
        code.push(0xc3);
        Some(Self {
            locals,
            code,
            kernel: OnceCell::new(),
        })
    }

    pub(super) fn profile_key(&self, state: &mut impl Hasher) {
        state.write(b"win64-int-v1");
        for local in self.locals {
            state.write(&local.unwrap_or(u32::MAX).to_le_bytes());
        }
        state.write(&self.code);
    }

    fn prepare(&self) -> Result<(), Fallback> {
        KERNELS.with_borrow_mut(|kernels| {
            let kernel = if let Some(kernel) = kernels.get(&self.code) {
                Rc::clone(kernel)
            } else {
                if kernels.len() >= MAX_KERNELS {
                    // A discarded SWF need not occupy the thread's code budget.
                    // Live methods keep their own Rc and remain callable.
                    kernels.retain(|_, code| Rc::strong_count(code) > 1);
                    if kernels.len() >= MAX_KERNELS {
                        return Err(Fallback::PoolFull);
                    }
                }
                let entry = if let Some(f) = crate::avm2_hot_cache::cached_native(&self.code) {
                    STATS.update(|mut s| {
                        s.cached_kernel_hits += 1;
                        s
                    });
                    Entry::Warm(f)
                } else {
                    let Some(kernel) = NativePage::single(&self.code) else {
                        return Err(Fallback::CannotMap);
                    };
                    crate::avm2_hot_cache::record_native(&self.code);
                    STATS.update(|mut s| {
                        s.jit_compilations += 1;
                        s
                    });
                    Entry::Owned(kernel)
                };
                let kernel = Rc::new(entry);
                kernels.insert(self.code.clone(), Rc::clone(&kernel));
                kernel
            };
            let _ = self.kernel.set(kernel);
            Ok(())
        })
    }

    pub(super) fn apply<'gc>(
        &self,
        promote: bool,
        mut local_value: impl FnMut(u32) -> Value<'gc>,
    ) -> Result<i32, Fallback> {
        let mut args = [0i32; 2];
        for (i, local) in self.locals.iter().enumerate() {
            if let Some(index) = local {
                let Value::Integer(n) = local_value(*index) else {
                    return Err(Fallback::Value);
                };
                args[i] = n;
            }
        }
        if promote {
            self.prepare()?;
        }
        Ok(
            match self
                .kernel
                .get()
                .expect("active integer method has a kernel")
                .as_ref()
            {
                Entry::Owned(kernel) => kernel.call(args),
                Entry::Warm(f) => f(args[0], args[1]),
            },
        )
    }
}

/// Recognize only bounded leaf code produced by this emitter. Each accepted
/// instruction unconditionally advances to the next one (or the final ret);
/// immediate bytes are never decoded as opcodes.
pub(crate) fn is_emitted_leaf(bytes: &[u8]) -> bool {
    let Some(body) = bytes.strip_prefix(&[0xf3, 0x0f, 0x1e, 0xfa]) else {
        return false;
    };
    let mut rest = match body {
        [0x8b, 0xc1 | 0xc2, rest @ ..] | [0xb8, _, _, _, _, rest @ ..] => rest,
        _ => return false,
    };
    for _ in 0..15 {
        rest = match rest {
            [0x03 | 0x2b | 0x23 | 0x0b | 0x33, 0xc1 | 0xc2, rest @ ..]
            | [0x0f, 0xaf, 0xc1 | 0xc2, rest @ ..]
            | [0x05 | 0x2d | 0x25 | 0x0d | 0x35, _, _, _, _, rest @ ..]
            | [0x69, 0xc0, _, _, _, _, rest @ ..] => rest,
            _ => return false,
        };
        if rest == [0xc3] {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aola_integer_jit_guard_failure_never_allocates_or_promotes() {
        let body = IntegerBody::recognize(&[
            Op::GetLocal { index: 1 },
            Op::GetLocal { index: 2 },
            Op::BitXor,
        ])
        .unwrap();
        let previous = STATS.get();
        for _ in 0..32 {
            assert_eq!(
                body.apply(true, |idx| if idx == 1 {
                    Value::Integer(4)
                } else {
                    Value::Number(0.5)
                }),
                Err(Fallback::Value)
            );
        }
        assert!(body.kernel.get().is_none());
        assert_eq!(STATS.get().jit_compilations, previous.jit_compilations);
        assert_eq!(STATS.get().cached_kernel_hits, previous.cached_kernel_hits);
    }

    #[test]
    fn aola_integer_jit_cache_accepts_only_complete_arithmetic_leaves() {
        let prefix = [0xf3, 0x0f, 0x1e, 0xfa, 0x8b, 0xc1];
        for rejected in [
            &[0xc3][..],               // A naked return is not an expression.
            &[0x03, 0x01, 0xc3],       // A memory operand.
            &[0x03, 0xc3, 0xc3],       // Reads EBX, which is not an argument.
            &[0x05, 1, 2, 0xc3],       // Truncated immediate.
            &[0xeb, 0xfe, 0xc3],       // An unrecognized opcode.
            &[0x03, 0xc2, 0xc3, 0xc3], // Trailing instructions.
        ] {
            assert!(!is_emitted_leaf(&[&prefix[..], rejected].concat()));
        }
        let ops = [0x0b, 0xc2].repeat(15);
        let longest = [&prefix[..], &ops, &[0xc3]].concat();
        assert!(is_emitted_leaf(&longest));
        let too_long = [&prefix[..], &ops, &[0x0b, 0xc2, 0xc3]].concat();
        assert!(!is_emitted_leaf(&too_long));
    }

    #[test]
    fn aola_integer_jit_matches_wrapping_ops_and_rejects_unsupported_methods() {
        let x = Op::GetLocal { index: 1 };
        let y = Op::GetLocal { index: 2 };
        for (op, expected) in [
            (Op::AddI, i32::wrapping_add as fn(i32, i32) -> i32),
            (Op::SubtractI, i32::wrapping_sub),
            (Op::MultiplyI, i32::wrapping_mul),
            (Op::BitAnd, |a, b| a & b),
            (Op::BitOr, |a, b| a | b),
            (Op::BitXor, |a, b| a ^ b),
        ] {
            for n in [i32::MIN, -1, 0, 1, i32::MAX] {
                let body =
                    IntegerBody::recognize(&[x, y, op, Op::PushInt { value: n }, op]).unwrap();
                assert!(is_emitted_leaf(&body.code));
                let kernel = NativePage::single(&body.code).unwrap();
                let input = [i32::MAX, -3];
                assert_eq!(
                    kernel.call(input),
                    expected(expected(input[0], input[1]), n)
                );
            }
        }
        let constants =
            IntegerBody::recognize(&[Op::PushUint { value: u32::MAX }, x, Op::SubtractI]).unwrap();
        assert!(is_emitted_leaf(&constants.code));
        assert!(!is_emitted_leaf(&[
            0xf3, 0x0f, 0x1e, 0xfa, 0x8b, 0xc1, 0xeb, 0xfe, 0xc3
        ]));
        assert!(!is_emitted_leaf(
            &[constants.code.as_slice(), &[0x90]].concat()
        ));
        assert_eq!(
            NativePage::single(&constants.code).unwrap().call([3, 0]),
            -4
        );
        let third = Op::GetLocal { index: 3 };
        assert!(IntegerBody::recognize(&[x, y, Op::AddI, third, Op::AddI]).is_none());
        assert!(
            IntegerBody::recognize(&[
                x,
                y,
                Op::Add {
                    inputs_integral: true
                }
            ])
            .is_none()
        );
        assert!(IntegerBody::recognize(&[x, Op::GetSlot { index: 0 }, Op::AddI]).is_none());
    }
}
