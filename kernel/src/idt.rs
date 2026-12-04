//TekitouOS/kernel/src/idt.rs
use core::arch::{asm, naked_asm};
use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};
use crate::pic;

#[repr(C)]
#[derive(Clone, Copy)]
struct IdtEntry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    type_attr: u8,
    offset_mid: u16,
    offset_high: u32,
    reserved: u32,
}

impl IdtEntry {
    const fn missing() -> Self {
        Self {
            offset_low: 0,
            selector: 0,
            ist: 0,
            type_attr: 0,
            offset_mid: 0,
            offset_high: 0,
            reserved: 0,
        }
    }

    fn new(handler: u64, selector: u16, ist: u8) -> Self {
        Self {
            offset_low: handler as u16,
            selector,
            ist: ist & 0b111,
            type_attr: 0x8E, // Present | DPL0 | 64bit Interrupt Gate
            offset_mid: (handler >> 16) as u16,
            offset_high: (handler >> 32) as u32,
            reserved: 0,
        }
    }
}

#[repr(C, align(16))]
struct Idt([IdtEntry; 256]);

static mut IDT: Idt = Idt([IdtEntry::missing(); 256]);

#[repr(C, packed)]
struct DescriptorTablePointer {
    limit: u16,
    base: u64,
}

#[repr(C)]
#[derive(Debug)]
pub struct InterruptStackFrame {
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

// ---- アセンブリ入口スタブ生成マクロ ----

/// エラーコードなし例外用の入口スタブ
///
/// 入口時点 (CPU が 5 個 = 40B を push 後):
///   [rsp +  0] rip  <-- InterruptStackFrame (rsp % 16 == 8)
/// caller-saved 9 個 (72B) を push すると rsp % 16 == 0 になる。
macro_rules! isr_no_err {
    ($stub:ident, $handler:path) => {
        const _: extern "sysv64" fn(&InterruptStackFrame) = $handler;

        #[unsafe(naked)]
        unsafe extern "C" fn $stub() {
            naked_asm!(
                "push rax",
                "push rcx",
                "push rdx",
                "push rsi",
                "push rdi",
                "push r8",
                "push r9",
                "push r10",
                "push r11",
                "lea rdi, [rsp + 72]", // 第1引数: &InterruptStackFrame
                "cld",                 // ABI 要件: DF = 0
                "call {handler}",
                "pop r11",
                "pop r10",
                "pop r9",
                "pop r8",
                "pop rdi",
                "pop rsi",
                "pop rdx",
                "pop rcx",
                "pop rax",
                "iretq",
                handler = sym $handler,
            );
        }
    };
}

/// エラーコードあり例外用の入口スタブ
///
/// 入口時点 (CPU が 6 個 = 48B を push 後):
///   [rsp +  8] rip         <-- InterruptStackFrame
///   [rsp +  0] error_code  (rsp % 16 == 0)
/// caller-saved 9 個 (72B) を push すると rsp % 16 == 8 になるため、
/// sub rsp, 8 で 16 バイト境界に揃えてから call する。
macro_rules! isr_with_err {
    ($stub:ident, $handler:path) => {
        const _: extern "sysv64" fn(&InterruptStackFrame, u64) = $handler;

        #[unsafe(naked)]
        unsafe extern "C" fn $stub() {
            naked_asm!(
                "push rax",
                "push rcx",
                "push rdx",
                "push rsi",
                "push rdi",
                "push r8",
                "push r9",
                "push r10",
                "push r11",
                "sub rsp, 8",          // 16 バイト境界に揃える
                "lea rdi, [rsp + 88]", // 第1引数: &InterruptStackFrame
                "mov rsi, [rsp + 80]", // 第2引数: error_code
                "cld",                 // ABI 要件: DF = 0
                "call {handler}",
                "add rsp, 8",
                "pop r11",
                "pop r10",
                "pop r9",
                "pop r8",
                "pop rdi",
                "pop rsi",
                "pop rdx",
                "pop rcx",
                "pop rax",
                "add rsp, 8",          // CPU が積んだ error_code を捨てる
                "iretq",
                handler = sym $handler,
            );
        }
    };
    ($stub:ident, $handler:path, diverging) => {
        const _: extern "sysv64" fn(&InterruptStackFrame, u64) -> ! = $handler;

        #[unsafe(naked)]
        unsafe extern "C" fn $stub() {
            naked_asm!(
                "push rax",
                "push rcx",
                "push rdx",
                "push rsi",
                "push rdi",
                "push r8",
                "push r9",
                "push r10",
                "push r11",
                "sub rsp, 8",
                "lea rdi, [rsp + 88]",
                "mov rsi, [rsp + 80]",
                "cld",
                "call {handler}",
                "ud2",
                handler = sym $handler,
            );
        }
    };
}

// ---- Rust 側ハンドラ ----

extern "sysv64" fn unhandled(frame: &InterruptStackFrame) {
    crate::fatal!("unhandled interrupt rip={:#x}", frame.rip);
}





extern "sysv64" fn breakpoint(frame: &InterruptStackFrame) {
    crate::println!("[EXCEPTION] #BP rip={:#x}", frame.rip);
}

extern "sysv64" fn invalid_opcode(frame: &InterruptStackFrame) {
    crate::fatal!("#UD rip={:#x}", frame.rip);
}

extern "sysv64" fn general_protection(frame: &InterruptStackFrame, code: u64) {
    crate::fatal!("#GP err={:#x} rip={:#x}", code, frame.rip);
}

extern "sysv64" fn page_fault(frame: &InterruptStackFrame, code: u64) {
    let cr2: u64;
    unsafe { asm!("mov {}, cr2", out(reg) cr2, options(nomem, nostack, preserves_flags)); }
    crate::fatal!(
        "#PF addr={:#x} err={:#x} (P={} W={} U={} RSVD={} I={}) rip={:#x}",
        cr2, code,
        code & 1, (code >> 1) & 1, (code >> 2) & 1, (code >> 3) & 1, (code >> 4) & 1,
        frame.rip
    );
}

extern "sysv64" fn double_fault(frame: &InterruptStackFrame, _code: u64) -> ! {
    crate::fatal!("#DF {:#x?}", frame);
}

extern "sysv64" fn divide_error(frame: &InterruptStackFrame) {
    crate::fatal!("#DE divide error rip={:#x}", frame.rip);
}

extern "sysv64" fn keyboard_irq(
    _frame: &InterruptStackFrame,
) {
    crate::keyboard::handle_interrupt();

    pic::eoi(1);
}


// ---- スタブの実体 ----
isr_no_err!(stub_unhandled, unhandled);
isr_no_err!(stub_breakpoint, breakpoint);
isr_no_err!(stub_invalid_opcode, invalid_opcode);
isr_with_err!(stub_double_fault, double_fault, diverging);
isr_with_err!(stub_general_protection, general_protection);
isr_with_err!(stub_page_fault, page_fault);
isr_no_err!(stub_divide_error, divide_error);
isr_no_err!(stub_keyboard, keyboard_irq);

pub fn init() {
    let cs = crate::gdt::KERNEL_CS; // GDT側のセレクタ定数に合わせる
    unsafe {
        let idt = &raw mut IDT;
        for e in (*idt).0.iter_mut() {
            *e = IdtEntry::new(stub_unhandled as *const () as usize as u64, cs, 0);
        }
        (*idt).0[0] = IdtEntry::new(stub_divide_error as *const () as usize as u64, cs, 0);
        (*idt).0[3]  = IdtEntry::new(stub_breakpoint as *const () as usize as u64, cs, 0);
        (*idt).0[6]  = IdtEntry::new(stub_invalid_opcode as *const () as usize as u64, cs, 0);
        (*idt).0[8]  = IdtEntry::new(stub_double_fault as *const () as usize as u64, cs, 1); // IST1
        (*idt).0[13] = IdtEntry::new(stub_general_protection as *const () as usize as u64, cs, 0);
        (*idt).0[14] = IdtEntry::new(stub_page_fault as *const () as usize as u64, cs, 0);
        (*idt).0[0x20] = IdtEntry::new(stub_timer as *const () as usize as u64, cs, 0);
        (*idt).0[0x21] = IdtEntry::new(stub_keyboard as *const () as usize as u64, cs, 0);

        let ptr = DescriptorTablePointer {
            limit: (size_of::<Idt>() - 1) as u16,
            base: idt as u64,
        };
        asm!("lidt [{}]", in(reg) &ptr, options(readonly, nostack, preserves_flags));

    }
}

pub static TICKS: AtomicU64 = AtomicU64::new(0);

extern "sysv64" fn timer(_f: &InterruptStackFrame) {
    TICKS.fetch_add(1, Ordering::Relaxed);
    pic::eoi(0);
}
isr_no_err!(stub_timer, timer);

