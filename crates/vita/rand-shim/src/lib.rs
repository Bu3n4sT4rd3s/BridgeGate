//! `rand::random` mínimo (xorshift sembrado con la hora) para los módulos P5 incluidos tal cual.
use std::sync::atomic::{AtomicU64, Ordering};

static STATE: AtomicU64 = AtomicU64::new(0);

fn next_u64() -> u64 {
    let mut s = STATE.load(Ordering::Relaxed);
    if s == 0 {
        s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0x9E37_79B9_7F4A_7C15) | 1;
    }
    s ^= s << 13;
    s ^= s >> 7;
    s ^= s << 17;
    STATE.store(s, Ordering::Relaxed);
    s
}

pub trait Random {
    fn sample() -> Self;
}
impl Random for f32 {
    fn sample() -> Self {
        (next_u64() >> 40) as f32 / (1u64 << 24) as f32
    }
}
impl Random for f64 {
    fn sample() -> Self {
        (next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}
impl Random for u32 {
    fn sample() -> Self {
        (next_u64() >> 32) as u32
    }
}
impl Random for u64 {
    fn sample() -> Self {
        next_u64()
    }
}
impl Random for bool {
    fn sample() -> Self {
        next_u64() & 1 == 1
    }
}

pub fn random<T: Random>() -> T {
    T::sample()
}
