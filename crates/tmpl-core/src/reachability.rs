//! Generic bounded Cartesian-product solver for finite-domain dead-branch detection.
//!
//! Shared by `md-tmpl` and `wgsl-tmpl` to prove at compile time whether a conditional branch
//! (`if`, `elif`, `else`) or guarded `case` arm is unsatisfiable across all legal combinations of
//! referenced finite-domain parameters and constants (`bool`, unit enums, integer enums, bounded
//! integer ranges, GPU type enums, and `option(...)` presence).
//!
//! Soundness guarantee: whenever the Cartesian product exceeds [`MAX_FINITE_PRODUCT_STATES`] or a
//! branch depends on an open-domain variable, [`search_finite_product`] conservatively returns
//! [`SatVerdict::Satisfiable`] so a reachable branch is **never** falsely rejected.

use alloc::vec;

/// Maximum single-variable integer-range cardinality expanded into discrete domain elements.
pub const MAX_RANGE_ENUMERATION: usize = 64;

/// Maximum total Cartesian-product assignments tested before conservatively assuming satisfiable.
pub const MAX_FINITE_PRODUCT_STATES: usize = 4_096;

/// Outcome of a bounded finite-domain satisfiability search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SatVerdict {
    /// At least one legal assignment satisfies the path constraints (or state budget exceeded).
    Satisfiable,
    /// Exhaustively proven: zero legal assignments across all declared domains satisfy the path.
    Unsatisfiable,
}

/// Exhaustively searches the Cartesian product of domain sizes `arities` (each `>= 1`), calling
/// `predicate(&indices)` for each tuple `[i_0, i_1, ..., i_{k-1}]` with `0 <= i_j < arities[j]`.
///
/// - If any domain is empty (`arity == 0`), returns [`SatVerdict::Unsatisfiable`].
/// - If the total product exceeds `max_states`, returns [`SatVerdict::Satisfiable`] immediately.
/// - If `arities` is empty (pure constant path), evaluates `predicate(&[])` once.
pub fn search_finite_product<F>(
    arities: &[usize],
    max_states: usize,
    mut predicate: F,
) -> SatVerdict
where
    F: FnMut(&[usize]) -> bool,
{
    let mut total: usize = 1;
    for &arity in arities {
        if arity == 0 {
            return SatVerdict::Unsatisfiable;
        }
        match total.checked_mul(arity) {
            Some(prod) if prod <= max_states => total = prod,
            _ => return SatVerdict::Satisfiable,
        }
    }
    if arities.is_empty() {
        return if predicate(&[]) {
            SatVerdict::Satisfiable
        } else {
            SatVerdict::Unsatisfiable
        };
    }

    let mut current = vec![0_usize; arities.len()];
    loop {
        if predicate(&current) {
            return SatVerdict::Satisfiable;
        }
        // Odometer increment across `arities`.
        let mut carry = true;
        for pos in (0..arities.len()).rev() {
            let next = current[pos] + 1;
            if next < arities[pos] {
                current[pos] = next;
                carry = false;
                break;
            }
            current[pos] = 0;
        }
        if carry {
            return SatVerdict::Unsatisfiable;
        }
    }
}
