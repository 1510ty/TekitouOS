//TekitouOS/kernel/src/gdt.rs
use core::arch::asm;
use core::mem::size_of;

pub const KERNEL_CS: u16 = 0x08;
pub const KERNEL_DS: u16 = 0x10;
const TSS_SELECTOR: u16 = 0x18;

/// IDT エントリの ist フィールドに入れる番号(1始まり)。
pub const DOUBLE_FAULT_IST: u8 = 1;

const IST_STACK_SIZE: usize = 4096 * 5;

// ---- TSS ----

#[repr(C, packed(4))]
struct Tss {
    _reserved0: u32,
    rsp: [u64; 3], // リング遷移時のスタック。ユーザーモード導入時に rsp[0] を使う
    _reserved1: u64,
    ist: [u64; 7], // IST1〜IST7
    _reserved2: u64,
    _reserved3: u16,
    iomap_base: u16,
}

const _: () = assert!(size_of::<Tss>() == 104);

#[repr(C, align(16))]
struct IstStack([u8; IST_STACK_SIZE]);

static mut DOUBLE_FAULT_STACK: IstStack = IstStack([0; IST_STACK_SIZE]);

static mut TSS: Tss = Tss {
    _reserved0: 0,
    rsp: [0; 3],
    _reserved1: 0,
    ist: [0; 7],
    _reserved2: 0,
    _reserved3: 0,
    iomap_base: size_of::<Tss>() as u16, // I/O ビットマップなし
};

// ---- GDT ----

const GDT_LEN: usize = 5;

static mut GDT: [u64; GDT_LEN] = [
    0,                     // 0x00: null
    0x00AF_9A00_0000_FFFF, // 0x08: カーネルコード (L=1)
    0x00CF_9200_0000_FFFF, // 0x10: カーネルデータ
    0,                     // 0x18: TSS 下位 ← init() で埋める
    0,                     // 0x20: TSS 上位
];

#[repr(C, packed)]
struct DescriptorTablePointer {
    limit: u16,
    base: u64,
}

pub fn init() {
    unsafe {
        // 1. TSS: IST1 に #DF 用スタックの「末尾」を入れる(スタックは下へ伸びる)
        let tss = &raw mut TSS;
        let stack_top = (&raw const DOUBLE_FAULT_STACK) as u64 + IST_STACK_SIZE as u64;
        (*tss).ist[(DOUBLE_FAULT_IST - 1) as usize] = stack_top;

        // 2. TSS ディスクリプタ(16バイト = 2スロット)を GDT に書く
        let base = tss as u64;
        let limit = (size_of::<Tss>() - 1) as u64;
        let gdt = &raw mut GDT;
        (*gdt)[3] = limit                      // limit[15:0]
            | ((base & 0x00FF_FFFF) << 16)     // base[23:0]
            | (0x89u64 << 40)                  // Present | 64bit TSS (Available)
            | ((base & 0xFF00_0000) << 32);    // base[31:24]
        (*gdt)[4] = base >> 32;                // base[63:32]

        // 3. GDT をロード
        let gdtr = DescriptorTablePointer {
            limit: (GDT_LEN * 8 - 1) as u16,
            base: gdt as u64,
        };
        asm!("lgdt [{}]", in(reg) &gdtr, options(readonly, nostack, preserves_flags));

        // 4. セグメントレジスタを新しい GDT のセレクタに入れ直す
        asm!(
        "push {cs}",             // CS は mov できないので far return で入れ替える
        "lea {tmp}, [rip + 2f]",
        "push {tmp}",
        "retfq",
        "2:",
        "mov ds, {ds:x}",
        "mov es, {ds:x}",
        "mov ss, {ds:x}",
        "xor {tmp:e}, {tmp:e}",  // FS/GS は null でよい
        "mov fs, {tmp:x}",
        "mov gs, {tmp:x}",
        cs = in(reg) KERNEL_CS as u64,
        ds = in(reg) KERNEL_DS,
        tmp = out(reg) _,
        );

        // 5. TSS をロード(GDT の TSS エントリに Busy ビットが書き込まれる)
        asm!("ltr {0:x}", in(reg) TSS_SELECTOR, options(nostack, preserves_flags));
    }
}