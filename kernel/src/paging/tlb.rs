
use core::arch::asm;

use super::{
    PAGE_ADDRESS_MASK,
    split_virtual_address,
};

/// 指定した仮想アドレスのTLBエントリを無効化する。
///
/// 現在のCPUで有効なアドレス空間に対して実行する。
///
/// # Safety
/// Ring0で実行すること。
pub unsafe fn invalidate_page(
    virtual_address: u64,
) -> bool {
    if split_virtual_address(virtual_address).is_none() {
        return false;
    }

    unsafe {
        asm!(
        "invlpg [{}]",
        in(reg) virtual_address,
        options(nostack, preserves_flags),
        );
    }

    true
}

/// 現在のアドレス空間のTLBをフラッシュする。
///
/// CR3を再ロードすることで、現在のPCIDに属する
/// 非Globalな変換キャッシュを無効化する。
///
/// # Safety
/// Ring0で実行すること。
pub unsafe fn flush_current() {
    let cr3: u64;

    unsafe {
        asm!(
        "mov {}, cr3",
        out(reg) cr3,
        options(nomem, nostack, preserves_flags),
        );

        asm!(
        "mov cr3, {}",
        in(reg) cr3,
        options(nostack, preserves_flags),
        );
    }
}

/// 現在使用中のPML4の物理アドレスを取得する。
///
/// # Safety
/// Ring0で実行すること。
pub unsafe fn current_pml4_address() -> u64 {
    let cr3: u64;

    unsafe {
        asm!(
        "mov {}, cr3",
        out(reg) cr3,
        options(nomem, nostack, preserves_flags),
        );
    }

    cr3 & PAGE_ADDRESS_MASK
}

/// CR3を切り替える。
///
/// 指定したPML4をCPUに使用させる。
///
/// 戻り値は切り替え前のCR3の生の値。
/// PCIDやキャッシュ属性の設定も含む。
///
/// # Safety
/// - Ring0で実行すること。
/// - 新しいPML4が有効であること。
/// - 現在実行中のコード・スタックなどが新しいPML4でも
///   正しくマッピングされていること。
pub unsafe fn switch_to(
    pml4_address: u64,
) -> Option<u64> {
    if !super::is_valid_table_address(pml4_address) {
        return None;
    }

    let previous_cr3: u64;

    unsafe {
        asm!(
        "mov {}, cr3",
        out(reg) previous_cr3,
        options(nomem, nostack, preserves_flags),
        );
    }

    // 現在のPCID、またはPWT/PCD設定を引き継ぐ。
    // bit 63（TLBフラッシュ抑制）は設定しない。
    let new_cr3 = pml4_address | (previous_cr3 & 0xFFF);

    unsafe {
        asm!(
        "mov cr3, {}",
        in(reg) new_cr3,
        options(nostack, preserves_flags),
        );
    }

    Some(previous_cr3)
}

/// 保存しておいたCR3を復元する。
///
/// # Safety
/// - Ring0で実行すること。
/// - CR3の値が以前に読み取った有効な値であること。
/// - 復元先のページテーブルが引き続き有効であること。
pub unsafe fn restore_cr3(cr3_value: u64) -> bool {
    if cr3_value & !(PAGE_ADDRESS_MASK | 0xFFF) != 0 {
        return false;
    }

    let pml4_address = cr3_value & PAGE_ADDRESS_MASK;

    if !super::is_valid_table_address(pml4_address) {
        return false;
    }

    unsafe {
        asm!(
        "mov cr3, {}",
        in(reg) cr3_value,
        options(nostack, preserves_flags),
        );
    }

    true
}

/// 指定されたPML4が現在使用中なら、そのページのTLBを無効化する。
///
/// 現在使用していないアドレス空間には何もしない。
///
/// # Safety
/// Ring0で実行すること。
pub(super) unsafe fn invalidate_page_if_current(
    pml4_address: u64,
    virtual_address: u64,
) {
    let current = unsafe {
        current_pml4_address()
    };

    if current == pml4_address {
        let _ = unsafe {
            invalidate_page(virtual_address)
        };
    }
}
