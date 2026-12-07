//! Deterministic, independent RNG streams (docs/03 §5).

pub use rand_chacha::ChaCha8Rng;
pub use rand_chacha::rand_core::Rng;

use rand_chacha::rand_core::SeedableRng;

/// Why a random number is being drawn. Each purpose gets its own family of streams.
///
/// **Append-only.** Values are part of every world's history: never reorder, renumber,
/// reuse or remove one. Add new purposes at the end with the next free number.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Hash, Debug)]
#[repr(u64)]
pub enum Purpose {
    /// Sampled death times and mortality rolls.
    Mortality = 1,
    /// Courtship and partner choice.
    Mating = 2,
    /// Conception rolls.
    Conception = 3,
    /// Inheritance and mutation of genes.
    Genetics = 4,
    /// Utility-AI decisions and tie-breaks.
    Decision = 5,
    /// Storylet selection and choices.
    Storylet = 6,
    /// The director's event picking.
    Director = 7,
    /// Social and strategy learning.
    Learning = 8,
    /// Name generation.
    Naming = 9,
    /// World generation and setup.
    WorldGen = 10,
}

impl Purpose {
    /// The stable numeric value mixed into the stream key.
    #[must_use]
    pub const fn as_u64(self) -> u64 {
        self as u64
    }
}

/// Deterministic, independent RNG stream for `(root_seed, purpose, entity, salt)`.
///
/// The 32-byte key is the four values as little-endian `u64`s in that order; the
/// ChaCha8 seed is the BLAKE3 hash of the key. Changing any input yields an
/// independent stream, and the result never depends on call order or threads.
/// `salt` is usually the event's `SimTime` or a per-entity counter.
#[must_use]
pub fn stream(root_seed: u64, purpose: Purpose, entity: u64, salt: u64) -> ChaCha8Rng {
    let mut key = [0u8; 32];
    key[..8].copy_from_slice(&root_seed.to_le_bytes());
    key[8..16].copy_from_slice(&purpose.as_u64().to_le_bytes());
    key[16..24].copy_from_slice(&entity.to_le_bytes());
    key[24..32].copy_from_slice(&salt.to_le_bytes());
    ChaCha8Rng::from_seed(*blake3::hash(&key).as_bytes())
}

/// A cheap one-shot draw in `[0, 1)` for bulk rolls where building a full stream would
/// dominate the cost (SplitMix64 over the four inputs). Same inputs, same value, everywhere.
#[must_use]
pub fn roll(root_seed: u64, purpose: Purpose, entity: u64, salt: u64) -> f64 {
    let mut z = root_seed
        ^ purpose.as_u64().wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ entity.wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ salt.wrapping_mul(0x94D0_49BB_1331_11EB);
    for _ in 0..2 {
        z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
    }
    (z >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const ALL_PURPOSES: [Purpose; 10] = [
        Purpose::Mortality,
        Purpose::Mating,
        Purpose::Conception,
        Purpose::Genetics,
        Purpose::Decision,
        Purpose::Storylet,
        Purpose::Director,
        Purpose::Learning,
        Purpose::Naming,
        Purpose::WorldGen,
    ];

    fn draws(mut rng: ChaCha8Rng, n: usize) -> Vec<u64> {
        (0..n).map(|_| rng.next_u64()).collect()
    }

    /// Fraction of bits that agree between two equally long draw sequences.
    fn bit_agreement(a: &[u64], b: &[u64]) -> f64 {
        let same: u32 = a.iter().zip(b).map(|(x, y)| (!(x ^ y)).count_ones()).sum();
        f64::from(same) / (64.0 * a.len() as f64)
    }

    /// Two streams are "independent" if no draw collides and about half the bits agree.
    fn assert_independent(a: &[u64], b: &[u64]) {
        assert!(a.iter().zip(b).all(|(x, y)| x != y), "streams share a draw");
        let agreement = bit_agreement(a, b);
        // 16384 bits: sigma is about 0.004, so this band is more than 12 sigma wide.
        assert!(
            (0.45..=0.55).contains(&agreement),
            "bit agreement {agreement}"
        );
    }

    /// Purpose numbers are persisted in every world: this test pins them.
    /// If it fails, someone reordered or renumbered `Purpose`. Revert; only append.
    #[test]
    fn purpose_values_are_frozen() {
        let expected: [(Purpose, u64); 10] = [
            (Purpose::Mortality, 1),
            (Purpose::Mating, 2),
            (Purpose::Conception, 3),
            (Purpose::Genetics, 4),
            (Purpose::Decision, 5),
            (Purpose::Storylet, 6),
            (Purpose::Director, 7),
            (Purpose::Learning, 8),
            (Purpose::Naming, 9),
            (Purpose::WorldGen, 10),
        ];
        assert_eq!(expected.len(), ALL_PURPOSES.len());
        for (purpose, value) in expected {
            assert_eq!(purpose.as_u64(), value, "{purpose:?}");
        }
    }

    /// Golden vectors: first 8 `u64` draws. They were computed by an independent
    /// Python implementation (BLAKE3 + a from-scratch ChaCha8), not by this crate.
    /// Any change, on any OS or CPU, breaks every saved world: treat as a bug.
    #[test]
    fn golden_vectors() {
        let cases: [(u64, Purpose, u64, u64, [u64; 8]); 3] = [
            (
                42,
                Purpose::Decision,
                7,
                1000,
                [
                    0x06f9_5bb8_8bd0_ea78,
                    0x6e60_7a2a_d816_598a,
                    0xe167_4d3f_744d_9d44,
                    0x2188_238d_97e3_6179,
                    0xc80b_c430_ba89_2651,
                    0x72aa_7d19_49e8_5779,
                    0x5b40_d773_6eb1_ce13,
                    0x42b2_eacf_c88e_4e49,
                ],
            ),
            (
                0,
                Purpose::Mortality,
                0,
                0,
                [
                    0x3e69_e482_9fa8_7ad6,
                    0xc5a2_668f_f8ce_9118,
                    0xa501_f313_9fbf_7de0,
                    0xcc4f_a355_b254_41bc,
                    0xf147_5efd_9e49_d64b,
                    0x4e5a_e33e_67c6_68e3,
                    0x6dc1_1309_c5ca_d509,
                    0x69b4_d751_09c1_e5eb,
                ],
            ),
            (
                u64::MAX,
                Purpose::WorldGen,
                u64::MAX,
                u64::MAX,
                [
                    0xe5c3_f782_5062_45df,
                    0xb5ba_3cc8_5465_9f12,
                    0x791e_14c8_5c60_8dc9,
                    0x1c16_1347_5617_e99f,
                    0x1578_80e7_33e4_34bb,
                    0x9b0d_92ca_d49f_9d63,
                    0xe327_6d68_b92d_5618,
                    0x3766_5f32_9898_49fa,
                ],
            ),
        ];
        for (seed, purpose, entity, salt, expected) in cases {
            let got = draws(stream(seed, purpose, entity, salt), 8);
            assert_eq!(
                got, expected,
                "stream({seed}, {purpose:?}, {entity}, {salt})"
            );
        }
    }

    #[test]
    fn same_inputs_same_sequence() {
        let a = draws(stream(1, Purpose::Genetics, 99, 12_345), 64);
        let b = draws(stream(1, Purpose::Genetics, 99, 12_345), 64);
        assert_eq!(a, b);
    }

    #[test]
    fn clones_continue_identically() {
        let mut rng = stream(5, Purpose::Naming, 1, 1);
        let _ = rng.next_u64();
        let copy = rng.clone();
        assert_eq!(draws(rng, 16), draws(copy, 16));
    }

    #[test]
    fn changing_any_one_input_gives_an_independent_stream() {
        const N: usize = 256;
        let base = draws(stream(1, Purpose::Decision, 10, 20), N);
        let variants = [
            ("seed", stream(2, Purpose::Decision, 10, 20)),
            ("purpose", stream(1, Purpose::Mating, 10, 20)),
            ("entity", stream(1, Purpose::Decision, 11, 20)),
            ("salt", stream(1, Purpose::Decision, 10, 21)),
            // Same values in different slots must not collide either.
            ("entity/salt swapped", stream(1, Purpose::Decision, 20, 10)),
        ];
        for (name, rng) in variants {
            let other = draws(rng, N);
            let result = std::panic::catch_unwind(|| assert_independent(&base, &other));
            assert!(
                result.is_ok(),
                "changing {name} did not give an independent stream"
            );
        }
    }

    #[test]
    fn every_purpose_gives_a_distinct_stream() {
        for (i, a) in ALL_PURPOSES.iter().enumerate() {
            for b in &ALL_PURPOSES[i + 1..] {
                let (x, y) = (draws(stream(7, *a, 3, 3), 4), draws(stream(7, *b, 3, 3), 4));
                assert_ne!(x, y, "{a:?} vs {b:?}");
            }
        }
    }

    #[test]
    fn adjacent_inputs_are_not_correlated() {
        // Sequential entity IDs and salts (the common case) must still look independent.
        const N: usize = 256;
        let base = draws(stream(0, Purpose::Mortality, 0, 0), N);
        for i in 1..=8u64 {
            assert_independent(&base, &draws(stream(0, Purpose::Mortality, i, 0), N));
            assert_independent(&base, &draws(stream(0, Purpose::Mortality, 0, i), N));
        }
    }

    proptest! {
        #[test]
        fn deterministic_for_any_input(seed in any::<u64>(), entity in any::<u64>(), salt in any::<u64>(), p in 0usize..10) {
            let purpose = ALL_PURPOSES[p];
            prop_assert_eq!(
                draws(stream(seed, purpose, entity, salt), 8),
                draws(stream(seed, purpose, entity, salt), 8)
            );
        }

        #[test]
        fn distinct_inputs_give_distinct_streams(
            a in (any::<u64>(), 0usize..10, any::<u64>(), any::<u64>()),
            b in (any::<u64>(), 0usize..10, any::<u64>(), any::<u64>()),
        ) {
            prop_assume!(a != b);
            let x = draws(stream(a.0, ALL_PURPOSES[a.1], a.2, a.3), 4);
            let y = draws(stream(b.0, ALL_PURPOSES[b.1], b.2, b.3), 4);
            prop_assert_ne!(x, y);
        }
    }
}
