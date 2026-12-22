//! Небольшой генератор случайных чисел (xorshift64*): для ботов и мест появления, не для защиты.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed | 1)
    }
    /// Зерно от системы: RandomState в std берёт его у ОС.
    pub fn from_os() -> Rng {
        use std::hash::{BuildHasher, Hasher};
        Rng::new(std::collections::hash_map::RandomState::new().build_hasher().finish())
    }
    /// Равномерно в [0, 1).
    pub fn f(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545F4914F6CDD1D) >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + self.f() * (b - a)
    }
    pub fn chance(&mut self, p: f64) -> bool {
        self.f() < p
    }
    /// Номер от 0 до n-1.
    pub fn below(&mut self, n: usize) -> usize {
        ((self.f() * n as f64) as usize).min(n.saturating_sub(1))
    }
    pub fn sign(&mut self) -> f64 {
        if self.chance(0.5) { -1.0 } else { 1.0 }
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}
