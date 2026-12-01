use core::arch::asm;

/// MSRを読み込む。
///
/// # Safety
/// - Ring 0で実行すること。
/// - 指定したMSRが読み取り可能であること。
pub(super) unsafe fn read(index: u32) -> u64 {
    let low: u32;
    let high: u32;

    unsafe {
        asm!(
        "rdmsr",
        in("ecx") index,
        out("eax") low,
        out("edx") high,
        options(nostack, preserves_flags),
        );
    }

    ((high as u64) << 32) | low as u64
}

/// MSRに書き込む。
///
/// # Safety
/// - Ring 0で実行すること。
/// - 指定したMSRへの書き込みが許可されていること。
pub(super) unsafe fn write(index: u32, value: u64) {
    unsafe {
        asm!(
        "wrmsr",
        in("ecx") index,
        in("eax") value as u32,
        in("edx") (value >> 32) as u32,
        options(nostack, preserves_flags),
        );
    }
}