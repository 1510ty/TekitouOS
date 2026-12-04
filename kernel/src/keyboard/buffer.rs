use core::sync::atomic::{
    AtomicU8,
    AtomicUsize,
    AtomicU64,
    Ordering,
};

const BUFFER_SIZE: usize = 256;
const BUFFER_MASK: usize = BUFFER_SIZE - 1;

// SPSCリングバッファ。
// Producer: IRQ1
// Consumer: メインループ

static BUFFER: [AtomicU8; BUFFER_SIZE] =
    [const { AtomicU8::new(0) }; BUFFER_SIZE];

static HEAD: AtomicUsize = AtomicUsize::new(0);
static TAIL: AtomicUsize = AtomicUsize::new(0);

static DROPPED: AtomicU64 = AtomicU64::new(0);

/// 割り込み側からスキャンコードを格納する。
pub fn push(scancode: u8) {
    let head = HEAD.load(Ordering::Relaxed);

    let next = (head + 1) & BUFFER_MASK;

    if next == TAIL.load(Ordering::Acquire) {
        DROPPED.fetch_add(1, Ordering::Relaxed);
        return;
    }

    BUFFER[head].store(scancode, Ordering::Relaxed);

    HEAD.store(next, Ordering::Release);
}

/// メインループ側からスキャンコードを取得する。
pub fn pop() -> Option<u8> {
    let tail = TAIL.load(Ordering::Relaxed);

    if tail == HEAD.load(Ordering::Acquire) {
        return None;
    }

    let scancode = BUFFER[tail].load(Ordering::Relaxed);

    TAIL.store(
        (tail + 1) & BUFFER_MASK,
        Ordering::Release,
    );

    Some(scancode)
}

/// バッファに格納できず破棄された数。
pub fn dropped_count() -> u64 {
    DROPPED.load(Ordering::Relaxed)
}