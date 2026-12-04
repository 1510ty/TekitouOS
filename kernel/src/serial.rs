// TekitouOS/kernel/src/serial.rs
//! COM1 シリアルポートへのポーリング出力。
//! ヒープ不要・割り込み不要で、panic ハンドラからも安全に使える。

use core::fmt::{self, Write};
use core::sync::atomic::{AtomicBool, Ordering};

const COM1: u16 = 0x3F8;

// レジスタオフセット
const REG_DATA: u16 = COM1 + 0; // THR/RBR (DLAB=0), DLL (DLAB=1)
const REG_IER: u16 = COM1 + 1;  // IER (DLAB=0), DLM (DLAB=1)
const REG_FCR: u16 = COM1 + 2;  // FIFO Control Register (書き込み専用)
const REG_LCR: u16 = COM1 + 3;  // Line Control Register
const REG_MCR: u16 = COM1 + 4;  // Modem Control Register
const REG_LSR: u16 = COM1 + 5;  // Line Status Register

const LCR_DLAB: u8 = 0x80;      // Divisor Latch Access Bit
const LCR_8N1: u8 = 0x03;       // 8 data bits, no parity, 1 stop bit
const FCR_ENABLE_FIFO: u8 = 0xC7; // FIFO enable + clear both queues + 14-byte threshold
const MCR_DTR_RTS_OUT2: u8 = 0x0B; // DTR + RTS + OUT2 (割り込みを出す設定だが、ポーリングなので実害なし)

const LSR_THR_EMPTY: u8 = 0x20; // Transmitter Holding Register Empty

static INITIALIZED: AtomicBool = AtomicBool::new(false);

#[inline(always)]
unsafe fn outb(port: u16, value: u8) {
    core::arch::asm!(
    "out dx, al",
    in("dx") port,
    in("al") value,
    options(nomem, nostack, preserves_flags)
    );
}

#[inline(always)]
unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    core::arch::asm!(
    "in al, dx",
    out("al") value,
    in("dx") port,
    options(nomem, nostack, preserves_flags)
    );
    value
}

/// COM1 を 115200 8N1 に初期化する。複数回呼んでもよい。
pub fn init() {
    // すでに初期化済みなら何もしない（再入安全）
    if INITIALIZED.swap(true, Ordering::SeqCst) {
        return;
    }

    unsafe {
        outb(REG_IER, 0x00);          // 割り込み無効
        outb(REG_LCR, LCR_DLAB);      // DLAB=1 でボーレート設定モード
        outb(REG_DATA, 0x01);         // DLL = 1  → 115200 baud (115200 = 1843200 / 16 / 1)
        outb(REG_IER, 0x00);          // DLM = 0
        outb(REG_LCR, LCR_8N1);       // DLAB=0 に戻して 8N1
        outb(REG_FCR, FCR_ENABLE_FIFO);// FIFO 有効化
        outb(REG_MCR, MCR_DTR_RTS_OUT2);
    }
}

/// 1バイト送信。送信バッファが空になるまで待つ。
pub fn write_byte(byte: u8) {
    if !INITIALIZED.load(Ordering::Acquire) {
        init();
    }

    unsafe {
        // THR Empty になるまでスピン
        while inb(REG_LSR) & LSR_THR_EMPTY == 0 {}
        outb(REG_DATA, byte);

        // '\n' を送ったら '\r' も送る（端末で復帰するように）
        if byte == b'\n' {
            while inb(REG_LSR) & LSR_THR_EMPTY == 0 {}
            outb(REG_DATA, b'\r');
        }
    }
}

pub fn write_str(s: &str) {
    for &b in s.as_bytes() {
        write_byte(b);
    }
}

/// `format_args!` を受け取って書き出す内部関数（マクロから呼ぶ）
pub fn _print(args: fmt::Arguments<'_>) {
    struct SerialWriter;
    impl Write for SerialWriter {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            write_str(s);
            Ok(())
        }
    }
    let mut w = SerialWriter;
    // 書き込みエラーは無視（シリアルが壊れててもパニックは避ける）
    let _ = w.write_fmt(args);
}