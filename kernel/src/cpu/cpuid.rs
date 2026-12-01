use core::arch::x86_64::__cpuid;

/// CPUがNX（Execute Disable）に対応しているか確認する。
pub(super) fn supports_nx() -> bool {
    // 利用可能な最大拡張CPUIDリーフを取得。
    let max_leaf = unsafe {
        __cpuid(0x8000_0000)
    };

    if max_leaf.eax < 0x8000_0001 {
        return false;
    }

    // Extended Feature Bitsを取得。
    let features = unsafe {
        __cpuid(0x8000_0001)
    };

    // EDX bit 20 = NX
    features.edx & (1 << 20) != 0
}