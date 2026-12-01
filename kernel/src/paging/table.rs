
use super::{
    flags,
    PageTable,
    PageTableEntry,
    PAGE_ADDRESS_MASK,
    PAGE_SIZE,
    PAGE_TABLE_ENTRIES,
};

/// ページテーブル用の物理ページを1つ確保する。
///
/// 戻り値はページテーブルの先頭物理アドレス。
/// 確保したページはゼロ初期化済み。
pub fn allocate_table() -> Option<u64> {
    let physical_address = crate::memory::allocate_page()?;

    if physical_address % PAGE_SIZE != 0
        || physical_address & !PAGE_ADDRESS_MASK != 0
    {
        let _ = crate::memory::free_page(physical_address);
        return None;
    }

    Some(physical_address)
}

/// 物理アドレスからページテーブルへのポインタを取得する。
///
/// 現在のUEFI由来のIdentity Mappingを前提とする。
unsafe fn table_pointer(
    physical_address: u64,
) -> Option<*mut PageTable> {
    if physical_address == 0
        || physical_address % PAGE_SIZE != 0
        || physical_address & !PAGE_ADDRESS_MASK != 0
    {
        return None;
    }

    let virtual_address = usize::try_from(physical_address).ok()?;

    Some(virtual_address as *mut PageTable)
}

/// ページテーブルとして使用できる物理アドレスか確認する。
pub fn is_valid_table_address(address: u64) -> bool {
    address != 0
        && address % PAGE_SIZE == 0
        && address & !PAGE_ADDRESS_MASK == 0
        && usize::try_from(address).is_ok()
}

/// ページテーブルのエントリを読み込む。
pub unsafe fn read_table_entry(
    table_address: u64,
    index: usize,
) -> Option<PageTableEntry> {
    let pointer = unsafe {
        table_pointer(table_address)?
    };

    unsafe {
        (&*pointer).get(index)
    }
}

/// ページテーブルのエントリを書き込む。
pub unsafe fn write_table_entry(
    table_address: u64,
    index: usize,
    entry: PageTableEntry,
) -> bool {
    let pointer = match unsafe {
        table_pointer(table_address)
    } {
        Some(pointer) => pointer,
        None => return false,
    };

    unsafe {
        (&mut *pointer).set(index, entry)
    }
}

/// ページテーブルが完全に空か確認する。
pub unsafe fn is_table_empty(
    table_address: u64,
) -> bool {
    if !is_valid_table_address(table_address) {
        return false;
    }

    let pointer = match unsafe {
        table_pointer(table_address)
    } {
        Some(pointer) => pointer,
        None => return false,
    };

    for index in 0..PAGE_TABLE_ENTRIES {
        let entry = match unsafe {
            (&*pointer).get(index)
        } {
            Some(entry) => entry,
            None => return false,
        };

        if !entry.is_empty() {
            return false;
        }
    }

    true
}

/// 空になった下位ページテーブルを解放する。
///
/// 解放対象のページはmemoryアロケータで確保されたものに限る。
pub unsafe fn try_reclaim_empty_table(
    parent_address: u64,
    parent_index: usize,
    child_address: u64,
) {
    if !unsafe {
        is_table_empty(child_address)
    } {
        return;
    }

    let parent_entry = match unsafe {
        read_table_entry(parent_address, parent_index)
    } {
        Some(entry) => entry,
        None => return,
    };

    if !parent_entry.is_present()
        || parent_entry.raw() & flags::HUGE_PAGE != 0
        || parent_entry.physical_address() != child_address
    {
        return;
    }

    if !unsafe {
        write_table_entry(
            parent_address,
            parent_index,
            PageTableEntry::EMPTY,
        )
    } {
        return;
    }

    if !crate::memory::free_page(child_address) {
        let _ = unsafe {
            write_table_entry(
                parent_address,
                parent_index,
                parent_entry,
            )
        };
    }
}
