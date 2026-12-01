
use crate::{memory, paging};
use crate::memory::free_page;

const PAGE_SIZE: u64 = 4096;
const PAGE_SIZE_USIZE: usize = PAGE_SIZE as usize;

const MIN_GROW_PAGES: usize = 16;

// 1つのPML4エントリに収まるヒープ領域。
const HEAP_START: u64 = 0xFFFF_9000_0000_0000;
const HEAP_END: u64 = 0xFFFF_9080_0000_0000;

// ヒープページは読み書き可能・実行不可。
const HEAP_PAGE_FLAGS: u64 =
    paging::flags::WRITABLE
        | paging::flags::NO_EXECUTE;


/// 現在使用中のPML4を取得する。
fn current_root() -> u64 {
    unsafe {
        paging::tlb::current_pml4_address()
    }
}

/// ヒープを初期化する。
///
/// アンカーページをマッピングし、
/// 次に使用する仮想アドレスを返す。
///
/// # 注意
/// AddressSpaceが作成される前に実行すること。
pub(super) fn initialize() -> Option<u64> {
    let root = current_root();

    let start_indices =
        paging::split_virtual_address(HEAP_START)?;

    let end_indices =
        paging::split_virtual_address(HEAP_END - 1)?;

    // 開始と終了が同じPML4エントリに属すること。
    if start_indices.pml4 != end_indices.pml4 {
        return None;
    }

    // ヒープ用PML4エントリが空であることを確認。
    let pml4_entry = unsafe {
        paging::read_table_entry(
            root,
            start_indices.pml4,
        )?
    };



    if !pml4_entry.is_empty() {
        return None;
    }

    // アンカーページを確保する。
    let physical_address =
        memory::allocate_page()?;

    // ヒープの先頭にマッピングする。
    let mapped = unsafe {
        paging::map_page(
            root,
            HEAP_START,
            physical_address,
            HEAP_PAGE_FLAGS,
        )
    };

    if !mapped {
        let _ = memory::free_page(physical_address);
        return None;
    }

    // アンカーページの次からヒープとして使用する。
    HEAP_START.checked_add(PAGE_SIZE)
}

/// ヒープ領域を拡張する。
///
/// 成功時は (仮想アドレス, 確保サイズ) を返す。
pub(super) fn grow(
    next_virtual: &mut u64,
    required_bytes: usize,
) -> Option<(u64, usize)> {
    if required_bytes == 0 {
        return None;
    }

    // 必要なページ数を計算する。
    let required_pages = required_bytes
        .checked_add(PAGE_SIZE_USIZE - 1)?
        / PAGE_SIZE_USIZE;

    let page_count =
        required_pages.max(MIN_GROW_PAGES);

    let allocation_bytes =
        page_count.checked_mul(PAGE_SIZE_USIZE)?;

    let allocation_bytes_u64 =
        u64::try_from(allocation_bytes).ok()?;

    // 仮想アドレス範囲を検証する。
    let virtual_start = *next_virtual;

    let virtual_end = virtual_start
        .checked_add(allocation_bytes_u64)?;

    if virtual_start < HEAP_START + PAGE_SIZE
        || virtual_end > HEAP_END
    {
        return None;
    }

    let root = current_root();

    // 現在のアドレス空間にもヒープ用PML4エントリが
    // 継承されていることを確認する。
    let indices =
        paging::split_virtual_address(virtual_start)?;

    let last_indices =
        paging::split_virtual_address(virtual_end - 1)?;

    if indices.pml4 != last_indices.pml4 {
        return None;
    }

    let pml4_entry = unsafe {
        paging::read_table_entry(
            root,
            indices.pml4,
        )?
    };

    if pml4_entry.is_empty() {
        return None;
    }

    // 連続した物理ページを確保する。
    let physical_start =
        memory::allocate_pages(page_count)?;

    let mut mapped_pages = 0usize;

    // 物理ページを1ページずつマッピングする。
    for index in 0..page_count {
        let offset =
            (index as u64) * PAGE_SIZE;

        let virtual_address =
            virtual_start + offset;

        let physical_address =
            physical_start + offset;

        let success = unsafe {
            paging::map_page(
                root,
                virtual_address,
                physical_address,
                HEAP_PAGE_FLAGS,
            )
        };

        if !success {
            // 失敗したページ自体がマッピング済みか確認する。
            if unsafe {
                paging::translate(root, virtual_address)
            } == Some(physical_address)
            {
                mapped_pages += 1;
            }

            // マッピング済みのページを解除する。
            let rollback_success = rollback(
                root,
                virtual_start,
                physical_start,
                mapped_pages,
            );

            // 全ページを解除できた場合だけ物理ページを解放する。
            if rollback_success {
                let _ = memory::free_pages(
                    physical_start,
                    page_count,
                );
            }

            return None;
        }

        mapped_pages += 1;
    }

    // マッピングがすべて成功した。
    *next_virtual = virtual_end;

    Some((virtual_start, allocation_bytes))
}

/// マッピング済みページを逆順に解除する。
///
/// 全ページの解除に成功した場合のみtrue。
fn rollback(
    root: u64,
    virtual_start: u64,
    physical_start: u64,
    page_count: usize,
) -> bool {
    let mut success = true;

    for index in (0..page_count).rev() {
        let offset = (index as u64) * PAGE_SIZE;

        let virtual_address =
            virtual_start + offset;

        let expected_physical =
            physical_start + offset;

        let actual = unsafe {
            paging::unmap_page(
                root,
                virtual_address,
            )
        };

        if actual != Some(expected_physical) {
            success = false;
        }
    }

    success
}
