//! Deterministic, dependency-free 64-bit and 128-bit FNV-1a streaming hashers.
//!
//! Used across `md-tmpl` and `wgsl-tmpl` for stable `source_hash()` content digests, incremental
//! build-cache keys, and hot-reload contract tokens.

/// 64-bit FNV-1a offset basis.
pub const FNV64_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;

/// 64-bit FNV-1a prime.
pub const FNV64_PRIME: u64 = 0x0000_0100_0000_01b3;

/// 128-bit FNV-1a offset basis.
pub const FNV128_OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;

/// 128-bit FNV-1a prime.
pub const FNV128_PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

/// Streaming 64-bit FNV-1a hasher (usable in `const` contexts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hasher64 {
    state: u64,
}

impl Default for Hasher64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Hasher64 {
    /// Creates a new 64-bit FNV-1a hasher initialized to [`FNV64_OFFSET`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: FNV64_OFFSET,
        }
    }

    /// Feeds raw bytes into the digest.
    #[inline]
    pub const fn write_bytes(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() {
            self.state ^= bytes[i] as u64;
            self.state = self.state.wrapping_mul(FNV64_PRIME);
            i += 1;
        }
    }

    /// Feeds a single byte into the digest.
    #[inline]
    pub const fn write_u8(&mut self, value: u8) {
        self.write_bytes(&[value]);
    }

    /// Feeds a little-endian `u64` into the digest.
    #[inline]
    pub const fn write_u64(&mut self, value: u64) {
        self.write_bytes(&value.to_le_bytes());
    }

    /// Feeds a length-prefixed UTF-8 string into the digest (preventing concatenation collisions).
    #[inline]
    pub const fn write_str(&mut self, text: &str) {
        self.write_u64(text.len() as u64);
        self.write_bytes(text.as_bytes());
    }

    /// Returns the finalized 64-bit digest.
    #[must_use]
    #[inline]
    pub const fn finish(self) -> u64 {
        self.state
    }
}

/// Computes the 64-bit FNV-1a hash of `bytes` in a single call.
#[must_use]
#[inline]
pub const fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h = Hasher64::new();
    h.write_bytes(bytes);
    h.finish()
}

/// Streaming 128-bit FNV-1a hasher for collision-resistant cache and contract keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hasher128 {
    state: u128,
}

impl Default for Hasher128 {
    fn default() -> Self {
        Self::new()
    }
}

impl Hasher128 {
    /// Creates a new 128-bit FNV-1a hasher initialized to [`FNV128_OFFSET`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: FNV128_OFFSET,
        }
    }

    /// Feeds raw bytes into the digest.
    #[inline]
    pub const fn write_bytes(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i < bytes.len() {
            self.state ^= bytes[i] as u128;
            self.state = self.state.wrapping_mul(FNV128_PRIME);
            i += 1;
        }
    }

    /// Feeds a single byte into the digest.
    #[inline]
    pub const fn write_u8(&mut self, value: u8) {
        self.write_bytes(&[value]);
    }

    /// Feeds a little-endian `u32` into the digest.
    #[inline]
    pub const fn write_u32(&mut self, value: u32) {
        self.write_bytes(&value.to_le_bytes());
    }

    /// Feeds a little-endian `u64` into the digest.
    #[inline]
    pub const fn write_u64(&mut self, value: u64) {
        self.write_bytes(&value.to_le_bytes());
    }

    /// Feeds a little-endian `u128` into the digest.
    #[inline]
    pub const fn write_u128(&mut self, value: u128) {
        self.write_bytes(&value.to_le_bytes());
    }

    /// Feeds a length-prefixed UTF-8 string into the digest.
    #[inline]
    pub const fn write_str(&mut self, text: &str) {
        self.write_u64(text.len() as u64);
        self.write_bytes(text.as_bytes());
    }

    /// Returns the finalized 128-bit digest.
    #[must_use]
    #[inline]
    pub const fn finish(self) -> u128 {
        self.state
    }
}

/// Computes the 128-bit FNV-1a hash of `bytes` in a single call.
#[must_use]
#[inline]
pub const fn fnv1a_128(bytes: &[u8]) -> u128 {
    let mut h = Hasher128::new();
    h.write_bytes(bytes);
    h.finish()
}
