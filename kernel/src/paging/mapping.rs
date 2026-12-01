use crate::paging::{is_valid_table_address, PAGE_SIZE, PAGE_ADDRESS_MASK, ENTRY_FLAGS_MASK, flags, PageTableEntry, read_table_entry, allocate_table, write_table_entry, tlb, try_reclaim_empty_table, PAGE_PROTECTION_FLAGS};
use crate::paging::address::split_virtual_address;



/// 4KiBページを仮想アドレスにマッピングする。
///
/// 必要な中間ページテーブルは自動的に確保する。
/// Presentフラグは自動的に設定される。
///
/// # Safety
/// - PML4および既存のページテーブルが有効であること。
/// - それらの物理アドレスが現在のアドレス空間でIdentity Mappingされていること。
/// - 同じページテーブルを同時に変更しないこと。
pub unsafe fn map_page(
    pml4_address: u64,
    virtual_address: u64,
    physical_address: u64,
    entry_flags: u64,
) -> bool {
    // アドレスの基本検証。
    if !is_valid_table_address(pml4_address)
        || physical_address % PAGE_SIZE != 0
        || physical_address & !PAGE_ADDRESS_MASK != 0
        || entry_flags & !ENTRY_FLAGS_MASK != 0
    {
        return false;
    }

    // 4KiBページではPTEのbit 7はPAT。
    // 現段階ではPATをサポートしない。
    if entry_flags & flags::HUGE_PAGE != 0 {
        return false;
    }

    // NXを使用する場合はNXEが必要。
    if entry_flags & flags::NO_EXECUTE != 0
        && !is_nxe_enabled()
    {
        return false;
    }

    // 仮想アドレスを分解する。
    let indices = match split_virtual_address(virtual_address) {
        Some(indices) => indices,
        None => return false,
    };

    // 4KiB境界に整列している必要がある。
    if indices.offset != 0 {
        return false;
    }

    let leaf_flags = entry_flags | flags::PRESENT;

    if PageTableEntry::new(physical_address, leaf_flags).is_none() {
        return false;
    }

    let table_indices = [
        indices.pml4,
        indices.pdpt,
        indices.pd,
    ];

    // --------------------------------------------------
    // 既存のページテーブルを確認する。
    // --------------------------------------------------

    let mut current_table = pml4_address;
    let mut missing_level = None;

    for (level, index) in table_indices.iter().copied().enumerate() {
        let entry = match unsafe {
            read_table_entry(current_table, index)
        } {
            Some(entry) => entry,
            None => return false,
        };

        if entry.is_empty() {
            missing_level = Some(level);
            break;
        }

        if !entry.is_present() {
            return false;
        }

        // PML4・PDPT・PDの途中にHuge Pageがある場合は
        // 今回の4KiBマッピングでは扱えない。
        if entry.raw() & flags::HUGE_PAGE != 0 {
            return false;
        }

        // 上位階層のNXによって実行が禁止されている場合、
        // 実行可能なページはマッピングできない。
        if entry.is_no_execute()
            && leaf_flags & flags::NO_EXECUTE == 0
        {
            return false;
        }

        current_table = entry.physical_address();

        if !is_valid_table_address(current_table) {
            return false;
        }
    }

    // すべての中間テーブルが存在する場合、
    // 既存のPTEと衝突しないことを確認する。
    if missing_level.is_none() {
        let leaf = match unsafe {
            read_table_entry(current_table, indices.pt)
        } {
            Some(entry) => entry,
            None => return false,
        };

        if !leaf.is_empty() {
            return false;
        }
    }

    // --------------------------------------------------
    // 不足しているページテーブルを確保する。
    // --------------------------------------------------

    let missing_count = match missing_level {
        Some(level) => 3 - level,
        None => 0,
    };

    let mut allocated_tables = [0u64; 3];

    for index in 0..missing_count {
        match allocate_table() {
            Some(address) => {
                allocated_tables[index] = address;
            }
            None => {
                // 確保に失敗したら、途中まで確保したページを解放する。
                for allocated in allocated_tables.iter().take(index) {
                    let _ = crate::memory::free_page(*allocated);
                }

                return false;
            }
        }
    }

    // --------------------------------------------------
    // PML4 → PDPT → PD → PTの順に接続する。
    // --------------------------------------------------

    let parent_flags =
        flags::PRESENT
            | (leaf_flags & (flags::WRITABLE | flags::USER));

    current_table = pml4_address;

    let mut allocation_index = 0;

    for index in table_indices {
        let entry = match unsafe {
            read_table_entry(current_table, index)
        } {
            Some(entry) => entry,
            None => return false,
        };

        if entry.is_empty() {
            // 不足しているテーブルを接続する。
            let child_address = allocated_tables[allocation_index];
            allocation_index += 1;

            let child_entry = match PageTableEntry::new(
                child_address,
                parent_flags,
            ) {
                Some(entry) => entry,
                None => return false,
            };

            if !unsafe {
                write_table_entry(
                    current_table,
                    index,
                    child_entry,
                )
            } {
                return false;
            }

            current_table = child_address;
        } else {
            // 既存のテーブルを利用する。
            // 上位階層のWritable/User権限を必要に応じて許可する。
            let updated_entry = PageTableEntry::from_raw(
                entry.raw() | parent_flags,
            );

            if !unsafe {
                write_table_entry(
                    current_table,
                    index,
                    updated_entry,
                )
            } {
                return false;
            }

            current_table = entry.physical_address();
        }
    }

    // --------------------------------------------------
    // 最後のPTに物理アドレスを登録する。
    // --------------------------------------------------

    let leaf_entry = match PageTableEntry::new(
        physical_address,
        leaf_flags,
    ) {
        Some(entry) => entry,
        None => return false,
    };

    let success = unsafe {
        write_table_entry(
            current_table,
            indices.pt,
            leaf_entry,
        )
    };

    if !success {
        return false;
    }

    // このPML4が現在使用中ならTLBを更新する。
    unsafe {
        tlb::invalidate_page_if_current(
            pml4_address,
            virtual_address,
        );
    }

    true
}



/// 仮想アドレスを物理アドレスに変換する。
///
/// 4段ページテーブルをたどり、対応する物理アドレスを返す。
///
/// Huge Page（2MiB / 1GiB）は現在未対応。
///
/// # Safety
/// - PML4および各ページテーブルが有効であること。
/// - 各ページテーブルの物理アドレスが現在のアドレス空間で
///   Identity Mappingされていること。
/// - ページテーブルを同時に変更する処理が実行されていないこと。
pub unsafe fn translate(
    pml4_address: u64,
    virtual_address: u64,
) -> Option<u64> {
    // PML4の物理アドレスを検証する。
    if !is_valid_table_address(pml4_address) {
        return None;
    }

    // 仮想アドレスを4段階のインデックスに分解する。
    let indices = split_virtual_address(virtual_address)?;

    let table_indices = [
        indices.pml4,
        indices.pdpt,
        indices.pd,
    ];

    let mut current_table = pml4_address;

    // PML4 → PDPT → PD の順にたどる。
    for index in table_indices {
        let entry = unsafe {
            read_table_entry(current_table, index)?
        };

        // Presentでないエントリは未マッピング。
        if !entry.is_present() {
            return None;
        }

        // 中間階層にHuge Pageが設定されている場合は未対応。
        if entry.raw() & flags::HUGE_PAGE != 0 {
            return None;
        }

        current_table = entry.physical_address();

        // 次のページテーブルのアドレスを検証する。
        if !is_valid_table_address(current_table) {
            return None;
        }
    }

    // 最後のPTからPTEを取得する。
    let page_entry = unsafe {
        read_table_entry(current_table, indices.pt)?
    };

    if !page_entry.is_present() {
        return None;
    }

    // 物理ページの先頭アドレスにページ内オフセットを加える。
    page_entry
        .physical_address()
        .checked_add(indices.offset as u64)
}



/// 4KiBページのマッピングを解除する。
///
/// 成功すると解除した物理ページの先頭アドレスを返す。
/// マッピング先の物理ページ自体は解放しない。
///
/// 空になった下位ページテーブルは自動的に回収する。
///
/// Huge Pageは未対応。
///
/// # Safety
/// - PML4および各ページテーブルが有効であること。
/// - 各ページテーブルがIdentity Mappingされていること。
/// - 対象アドレス空間をCPUが現在使用していないこと。
/// - 他のCPUから同時にページテーブルを変更しないこと。
pub unsafe fn unmap_page(
    pml4_address: u64,
    virtual_address: u64,
) -> Option<u64> {
    if !is_valid_table_address(pml4_address) {
        return None;
    }

    let indices = split_virtual_address(virtual_address)?;

    if indices.offset != 0 {
        return None;
    }

    let table_indices = [
        indices.pml4,
        indices.pdpt,
        indices.pd,
    ];

    // 各階層の物理アドレスを保存する。
    let mut table_addresses = [0u64; 4];
    table_addresses[0] = pml4_address;

    // PML4 → PDPT → PD → PT
    for (level, index) in table_indices.iter().copied().enumerate() {
        let entry = unsafe {
            read_table_entry(
                table_addresses[level],
                index,
            )?
        };

        if !entry.is_present()
            || entry.raw() & flags::HUGE_PAGE != 0
        {
            return None;
        }

        let next_address = entry.physical_address();

        if !is_valid_table_address(next_address) {
            return None;
        }

        table_addresses[level + 1] = next_address;
    }

    // PTEを取得する。
    let page_entry = unsafe {
        read_table_entry(
            table_addresses[3],
            indices.pt,
        )?
    };

    if !page_entry.is_present() {
        return None;
    }

    let physical_address = page_entry.physical_address();

    // マッピングを解除する。
    if !unsafe {
        write_table_entry(
            table_addresses[3],
            indices.pt,
            PageTableEntry::EMPTY,
        )
    } {
        return None;
    }

    // 古い変換情報を無効化してからページテーブルを回収する。
    unsafe {
        tlb::invalidate_page_if_current(
            pml4_address,
            virtual_address,
        );
    }

    // 空になったページテーブルを下位から回収する。
    unsafe {
        // PTをPDから切り離す。
        try_reclaim_empty_table(
            table_addresses[2],
            indices.pd,
            table_addresses[3],
        );

        // PDをPDPTから切り離す。
        try_reclaim_empty_table(
            table_addresses[1],
            indices.pdpt,
            table_addresses[2],
        );

        // PDPTをPML4から切り離す。
        try_reclaim_empty_table(
            table_addresses[0],
            indices.pml4,
            table_addresses[1],
        );
    }

    Some(physical_address)
}

/// 既存の4KiBページのアクセス権限を変更する。
///
/// entry_flagsには以下のみ指定できる。
/// - WRITABLE
/// - USER
/// - NO_EXECUTE
///
/// 指定しなかった属性は無効になる。
/// PRESENTや物理アドレスは維持される。
///
/// Huge Pageは未対応。
///
/// # Safety
/// - PML4および各ページテーブルが有効であること。
/// - 各ページテーブルがIdentity Mappingされていること。
/// - 対象アドレス空間をCPUが現在使用していないこと。
/// - 他のCPUから同時にページテーブルを変更しないこと。
pub unsafe fn protect_page(
    pml4_address: u64,
    virtual_address: u64,
    entry_flags: u64,
) -> bool {
    // PML4の検証。
    if !is_valid_table_address(pml4_address) {
        return false;
    }

    // 仮想アドレスの検証。
    if virtual_address % PAGE_SIZE != 0 {
        return false;
    }

    // 未対応フラグが指定されていないか確認。
    if entry_flags & !PAGE_PROTECTION_FLAGS != 0 {
        return false;
    }

    // NXを使用する場合はNXEが必要。
    if entry_flags & flags::NO_EXECUTE != 0
        && !is_nxe_enabled()
    {
        return false;
    }

    let indices = match split_virtual_address(virtual_address) {
        Some(indices) => indices,
        None => return false,
    };

    let table_indices = [
        indices.pml4,
        indices.pdpt,
        indices.pd,
    ];

    let mut current_table = pml4_address;

    // 上位階層の情報を保存する。
    let mut parent_addresses = [0u64; 3];

    let mut parent_entries = [
        PageTableEntry::EMPTY;
        3
    ];

    // PML4 → PDPT → PDをたどる。
    for (level, index) in table_indices.iter().copied().enumerate() {
        parent_addresses[level] = current_table;

        let entry = match unsafe {
            read_table_entry(current_table, index)
        } {
            Some(entry) => entry,
            None => return false,
        };

        if !entry.is_present()
            || entry.raw() & flags::HUGE_PAGE != 0
        {
            return false;
        }

        // 上位階層でNXが設定されている場合、
        // このページだけ実行可能にはできない。
        if entry.is_no_execute()
            && entry_flags & flags::NO_EXECUTE == 0
        {
            return false;
        }

        parent_entries[level] = entry;

        current_table = entry.physical_address();

        if !is_valid_table_address(current_table) {
            return false;
        }
    }

    // 最後のPTEを取得する。
    let page_entry = match unsafe {
        read_table_entry(current_table, indices.pt)
    } {
        Some(entry) => entry,
        None => return false,
    };

    if !page_entry.is_present() {
        return false;
    }

    // 上位階層にも必要な権限を設定する。
    // 権限を削除すると兄弟ページにも影響するため、
    // 上位階層の権限は削除せず、必要なものだけ追加する。
    let required_parent_flags =
        entry_flags & (flags::WRITABLE | flags::USER);

    for level in 0..3 {
        let updated_entry = PageTableEntry::from_raw(
            parent_entries[level].raw()
                | required_parent_flags,
        );

        if updated_entry != parent_entries[level] {
            if !unsafe {
                write_table_entry(
                    parent_addresses[level],
                    table_indices[level],
                    updated_entry,
                )
            } {
                return false;
            }
        }
    }

    // PTEのアクセス権限だけを書き換える。
    // 物理アドレスや他の属性は維持する。
    let updated_page_entry = PageTableEntry::from_raw(
        (page_entry.raw() & !PAGE_PROTECTION_FLAGS)
            | entry_flags,
    );

    let success = unsafe {
        write_table_entry(
            current_table,
            indices.pt,
            updated_page_entry,
        )
    };

    if !success {
        return false;
    }

    unsafe {
        tlb::invalidate_page_if_current(
            pml4_address,
            virtual_address,
        );
    }

    true
}

/// IA32_EFER.NXEが有効か確認する。
fn is_nxe_enabled() -> bool {
    let eax: u32;
    let edx: u32;

    unsafe {
        core::arch::asm!(
        "rdmsr",
        in("ecx") 0xC000_0080u32,
        out("eax") eax,
        out("edx") edx,
        options(nomem, nostack, preserves_flags),
        );
    }

    let efer = ((edx as u64) << 32) | eax as u64;

    efer & (1 << 11) != 0
}