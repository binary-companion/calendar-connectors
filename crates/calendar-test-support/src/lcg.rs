//! The deterministic linear congruential generator used by malformed-input tests (conventions section 9), so the
//! cases are the same on every machine.

/// A deterministic pseudo-random generator: a 64-bit linear congruential state returning the top 31 bits.
pub struct Lcg(u64);

impl Lcg {
    /// Creates a generator with `seed` as its state.
    pub fn new(seed: u64) -> Lcg {
        Lcg(seed)
    }

    /// The next value.
    pub fn next_value(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    /// A value in `0..bound` (`bound` must not be zero).
    pub fn below(&mut self, bound: usize) -> usize {
        (self.next_value() % bound as u64) as usize
    }
}
