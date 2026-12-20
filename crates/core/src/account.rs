//! Guess whether two characters belong to the same WoW account.
//!
//! Account-wide achievements carry the same completion timestamp on every character of an
//! account. Friends who earn an achievement in the same group also share a timestamp, but only
//! for a small fraction of what both have completed. Measured on real characters: same account
//! 32–82 %, different accounts at most 14 %.

use std::collections::HashMap;

/// Achievement id → completion timestamp (ms since the epoch).
pub type Fingerprint = HashMap<u32, i64>;

/// Share of commonly completed achievements with an identical timestamp from which two
/// characters count as the same account.
pub const SAME_ACCOUNT_THRESHOLD: f32 = 0.25;

/// Below this many commonly completed achievements there is too little evidence.
const MIN_COMMON: usize = 20;

/// Fraction (0..=1) of achievements both completed that have the same timestamp.
/// Returns 0 when there is too little overlap to judge.
pub fn same_account_score(a: &Fingerprint, b: &Fingerprint) -> f32 {
    let (small, large) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    let mut common = 0usize;
    let mut equal = 0usize;
    for (id, ts) in small {
        if let Some(other) = large.get(id) {
            common += 1;
            if other == ts {
                equal += 1;
            }
        }
    }
    if common < MIN_COMMON {
        return 0.0;
    }
    equal as f32 / common as f32
}

/// Whether the score says "same account".
pub fn is_same_account(score: f32) -> bool {
    score >= SAME_ACCOUNT_THRESHOLD
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fp(pairs: impl IntoIterator<Item = (u32, i64)>) -> Fingerprint {
        pairs.into_iter().collect()
    }

    #[test]
    fn same_account_shares_most_timestamps() {
        let a = fp((0..100).map(|i| (i, 1_000 + i64::from(i))));
        // 60 account-wide achievements identical, 40 earned separately.
        let b = fp((0..100).map(|i| (i, if i < 60 { 1_000 + i64::from(i) } else { 9_999 })));
        let s = same_account_score(&a, &b);
        assert!((s - 0.6).abs() < 1e-6);
        assert!(is_same_account(s));
    }

    #[test]
    fn friends_share_few_timestamps() {
        let a = fp((0..100).map(|i| (i, 1_000 + i64::from(i))));
        // Ten achievements earned together in a group.
        let b = fp((0..100).map(|i| (i, if i < 10 { 1_000 + i64::from(i) } else { 5 })));
        assert!(!is_same_account(same_account_score(&a, &b)));
    }

    #[test]
    fn too_little_overlap_is_zero() {
        let a = fp((0..5).map(|i| (i, 1)));
        assert_eq!(same_account_score(&a, &a), 0.0);
    }
}
