// TekitouOS/kernel/src/pic.rs
use core::arch::asm;

unsafe fn outb(port: u16, v: u8) { asm!("out dx, al", in("dx") port, in("al") v, options(nomem, nostack, preserves_flags)); }
unsafe fn io_wait() { outb(0x80, 0); }

pub const PIC1_OFFSET: u8 = 0x20;
pub const PIC2_OFFSET: u8 = 0x28;

pub fn init_and_mask_all() {
    unsafe {
        outb(0x20, 0x11); io_wait();          // ICW1: init + ICW4
        outb(0xA0, 0x11); io_wait();
        outb(0x21, PIC1_OFFSET); io_wait();   // ICW2: ベクタオフセット
        outb(0xA1, PIC2_OFFSET); io_wait();
        outb(0x21, 0x04); io_wait();          // ICW3: slave は IRQ2
        outb(0xA1, 0x02); io_wait();
        outb(0x21, 0x01); io_wait();          // ICW4: 8086 mode
        outb(0xA1, 0x01); io_wait();
        outb(0x21, 0xFF);                     // 全マスク
        outb(0xA1, 0xFF);
    }
}

pub fn unmask(irq: u8) {
    unsafe {
        let (port, bit) = if irq < 8 { (0x21u16, irq) } else { (0xA1, irq - 8) };
        let mut m: u8; asm!("in al, dx", out("al") m, in("dx") port, options(nomem, nostack));
        m &= !(1 << bit);
        outb(port, m);
        if irq >= 8 { // slave をつなぐ IRQ2 も開ける
            let mut m1: u8; asm!("in al, dx", out("al") m1, in("dx") 0x21u16, options(nomem, nostack));
            outb(0x21, m1 & !(1 << 2));
        }
    }
}

pub fn eoi(irq: u8) {
    unsafe {
        if irq >= 8 { outb(0xA0, 0x20); }
        outb(0x20, 0x20);
    }
}

// PIT を 100Hz に設定
pub fn pit_init(hz: u32) {
    let div = (1_193_182 / hz) as u16;
    unsafe {
        outb(0x43, 0x36);              // ch0, lo/hi, mode3
        outb(0x40, div as u8);
        outb(0x40, (div >> 8) as u8);
    }
}