//! Seeded, deterministic randomness.
//!
//! The store itself never rolls dice: given the same events, it always reaches
//! the same state. The one place randomness is useful is *[exploration]*: a
//! [`Prober`](crate::Prober) sometimes probes a blind spot at random instead of
//! the hungriest one, because a fleet of identical agents all following the
//! strongest trail all walk into the same trap.
//!
//! For that to be reproducible, the crate carries its own tiny generator
//! instead of depending on a randomness library. [`Rng`] is `xoshiro256**`
//! seeded through `SplitMix64`: about sixty bytes of state, fast, and good
//! enough for choosing which question to ask next.
//!
//! # Not a security tool
//!
//! `Rng` is **not** cryptographically secure and must not be used for secrets,
//! tokens, or anything an adversary could influence by predicting outputs.
//!
//! [exploration]: crate::Prober

use core::hash::Hasher;

/// One round of `SplitMix64`: turns a seed into a well-mixed 64-bit value.
///
/// Used to expand a single seed word into the four words of generator state,
/// and as a cheap way to derive distinct [`Lineage`](crate::Lineage) keys.
#[must_use]
pub fn split_mix64(seed: u64) -> u64 {
    SplitMix64::new(seed).next_u64()
}

/// The `SplitMix64` generator: a counter stepped by the golden ratio, each
/// step hashed with a fixed mixing function.
struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next_u64(&mut self) -> u64 {
        const GOLDEN_GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;
        self.state = self.state.wrapping_add(GOLDEN_GAMMA);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// A small, seedable pseudo-random generator (xoshiro256\*\*).
///
/// Two generators built from the same seed produce the same sequence on every
/// platform. See the [module documentation](self) for why the crate includes
/// one and why it must not be used for security.
///
/// # Example
///
/// ```
/// use servo_mind::Rng;
///
/// let mut a = Rng::seed(42);
/// let mut b = Rng::seed(42);
/// assert_eq!(a.next_u64(), b.next_u64());
///
/// let mut c = Rng::seed(7);
/// assert_ne!(a.next_u64(), c.next_u64());
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Rng {
    state: [u64; 4],
}

impl Rng {
    /// Creates a generator from a single seed value.
    #[must_use]
    pub fn seed(seed: u64) -> Self {
        // Canonical seeding: four consecutive outputs of the SplitMix64
        // generator started at `seed`.
        let mut stream = SplitMix64::new(seed);
        let mut state = [0_u64; 4];
        for word in &mut state {
            *word = stream.next_u64();
        }
        Self { state }
    }

    /// Returns the next raw 64-bit value.
    pub fn next_u64(&mut self) -> u64 {
        // xoshiro256**, as published by Blackman and Vigna (2018).
        let result = self.state[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.state[1] << 17;
        self.state[2] ^= self.state[0];
        self.state[3] ^= self.state[1];
        self.state[1] ^= self.state[2];
        self.state[0] ^= self.state[3];
        self.state[2] ^= t;
        self.state[3] = self.state[3].rotate_left(45);
        result
    }

    /// Returns a value in `[0, 1)`.
    ///
    /// Uses the upper 53 bits so the result is exactly representable.
    #[must_use]
    pub fn next_f64(&mut self) -> f64 {
        f64::from_bits((self.next_u64() >> 11) | (0x3FF_u64 << 52)) - 1.0
    }

    /// Returns a value in `0..len`, or `None` when `len` is zero.
    #[must_use]
    pub fn next_index(&mut self, len: usize) -> Option<usize> {
        if len == 0 {
            return None;
        }
        // Multiply-shift sampling avoids the modulo bias of `x % len`.
        let len64 = len as u64;
        Some(((u128::from(self.next_u64()) * u128::from(len64)) >> 64) as usize)
    }
}

/// FNV-1a, used to derive stable 64-bit keys from hashable values.
///
/// It is a hashing *convenience* for grouping observations, not a
/// cryptographic digest.
#[derive(Clone, Copy, Debug)]
pub struct FnvHasher(u64);

impl Default for FnvHasher {
    fn default() -> Self {
        Self(OFFSET_BASIS)
    }
}

impl Hasher for FnvHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(PRIME);
        }
    }
}

const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_mix64_matches_reference_vectors() {
        let mut stream = SplitMix64::new(0);
        let expected = [
            0xE220_A839_7B1D_CDAF,
            0x6E78_9E6A_A1B9_65F4,
            0x06C4_5D18_8009_454F,
            0xF88B_B8A8_724C_81EC,
        ];
        for value in expected {
            assert_eq!(stream.next_u64(), value);
        }
        assert_eq!(split_mix64(0), 0xE220_A839_7B1D_CDAF);
    }

    #[test]
    fn xoshiro_matches_reference_vectors() {
        let mut rng = Rng::seed(0);
        let expected = [
            0x99EC_5F36_CB75_F2B4,
            0xBF6E_1F78_4956_452A,
            0x1A5F_849D_4933_E6E0,
            0x6AA5_94F1_262D_2D2C,
        ];
        for value in expected {
            assert_eq!(rng.next_u64(), value);
        }
    }

    #[test]
    fn floats_are_in_unit_range() {
        let mut rng = Rng::seed(1);
        for _ in 0..10_000 {
            let value = rng.next_f64();
            assert!((0.0..1.0).contains(&value), "out of range: {value}");
        }
    }

    #[test]
    fn indices_cover_every_slot() {
        let mut rng = Rng::seed(3);
        let mut seen = [false; 7];
        for _ in 0..10_000 {
            seen[rng.next_index(7).unwrap()] = true;
        }
        assert!(seen.iter().all(|hit| *hit));
        assert_eq!(rng.next_index(0), None);
    }

    #[test]
    fn fnv_matches_reference_vectors() {
        let mut hasher = FnvHasher::default();
        hasher.write(b"fire-extinguisher");
        assert_eq!(hasher.finish(), 0x341F_63BA_3D9A_7523);

        let empty = FnvHasher::default();
        assert_eq!(empty.finish(), OFFSET_BASIS);
    }
}
