
use core::alloc::Layout;
use core::mem::{align_of, size_of};
use core::ptr;

const ALLOCATION_MAGIC: u64 = 0x5445_4B49_544F_5548;

/// 空き領域を表すノード。
///
/// ノード自身を空き領域の先頭に配置する。
#[repr(C)]
pub(super) struct FreeBlock {
    size: usize,
    next: *mut FreeBlock,
}

/// 確保した領域の直前に配置するヘッダー。
///
/// 解放時に、元のFreeBlock全体を復元するために使用する。
#[repr(C)]
#[derive(Clone, Copy)]
struct AllocationHeader {
    magic: u64,
    block_start: usize,
    block_size: usize,
    requested_size: usize,
    requested_align: usize,
}

/// 値を指定したアラインメントに切り上げる。
fn align_up(value: usize, alignment: usize) -> Option<usize> {
    if alignment == 0 {
        return None;
    }

    let remainder = value % alignment;

    if remainder == 0 {
        Some(value)
    } else {
        value.checked_add(alignment - remainder)
    }
}

/// Free ListからFirst Fitで領域を確保する。
///
/// 成功時はユーザー領域のポインタを返す。
/// 失敗時はnullを返す。
///
/// # Safety
/// - Free Listが有効であること。
/// - 呼び出し側でFree Listへの同時アクセスを防止すること。
pub(super) unsafe fn allocate(
    head: &mut *mut FreeBlock,
    layout: Layout,
) -> *mut u8 {
    // ゼロサイズの割り当てには、非NULLの整列済みダングリングポインタを返す。
    if layout.size() == 0 {
        return layout.align() as *mut u8;
    }

    let alignment = layout
        .align()
        .max(align_of::<AllocationHeader>());

    let mut previous: *mut FreeBlock = ptr::null_mut();
    let mut current = *head;

    // アドレス順に並んだFree Listを先頭から探索する。
    while !current.is_null() {
        let block_start = current as usize;

        let block_size = unsafe {
            (*current).size
        };

        let block_next = unsafe {
            (*current).next
        };

        let block_end = match block_start.checked_add(block_size) {
            Some(value) => value,
            None => return ptr::null_mut(),
        };

        // ヘッダーの後ろから、要求アラインメントに合わせる。
        let header_end = match block_start.checked_add(
            size_of::<AllocationHeader>(),
        ) {
            Some(value) => value,
            None => return ptr::null_mut(),
        };

        let user_start = match align_up(
            header_end,
            alignment,
        ) {
            Some(value) => value,
            None => return ptr::null_mut(),
        };

        let user_end = match user_start.checked_add(layout.size()) {
            Some(value) => value,
            None => return ptr::null_mut(),
        };

        // FreeBlockの配置に必要なアラインメントを確保する。
        let allocation_end = match align_up(
            user_end,
            align_of::<FreeBlock>(),
        ) {
            Some(value) => value,
            None => return ptr::null_mut(),
        };

        if allocation_end <= block_end {
            let remainder_size = block_end - allocation_end;

            let allocated_size;

            if remainder_size >= size_of::<FreeBlock>() {
                // 余りが十分に大きければ、残りをFreeBlockとして再利用する。
                let remainder = allocation_end as *mut FreeBlock;

                unsafe {
                    remainder.write(FreeBlock {
                        size: remainder_size,
                        next: block_next,
                    });
                }

                if previous.is_null() {
                    *head = remainder;
                } else {
                    unsafe {
                        (*previous).next = remainder;
                    }
                }

                allocated_size = allocation_end - block_start;
            } else {
                // 小さすぎる余りは分割せず、ブロック全体を割り当てる。
                if previous.is_null() {
                    *head = block_next;
                } else {
                    unsafe {
                        (*previous).next = block_next;
                    }
                }

                allocated_size = block_size;
            }

            // ユーザー領域の直前にヘッダーを配置する。
            let header_address =
                user_start - size_of::<AllocationHeader>();

            let header =
                header_address as *mut AllocationHeader;

            unsafe {
                header.write(AllocationHeader {
                    magic: ALLOCATION_MAGIC,
                    block_start,
                    block_size: allocated_size,
                    requested_size: layout.size(),
                    requested_align: layout.align(),
                });
            }

            return user_start as *mut u8;
        }

        previous = current;
        current = block_next;
    }

    ptr::null_mut()
}

/// 確保済み領域を解放する。
///
/// ヘッダーから元のFreeBlockの位置とサイズを復元する。
///
/// # Safety
/// - pointerがこのアロケータによって確保されたポインタであること。
/// - layoutが確保時と同じであること。
/// - Free Listへの同時アクセスが防止されていること。
pub(super) unsafe fn deallocate(
    head: &mut *mut FreeBlock,
    pointer: *mut u8,
    layout: Layout,
) -> bool {
    if pointer.is_null() {
        return false;
    }

    // ゼロサイズの割り当てには実際の領域が存在しない。
    if layout.size() == 0 {
        return true;
    }

    let pointer_address = pointer as usize;

    if pointer_address < size_of::<AllocationHeader>()
        || pointer_address % layout.align() != 0
    {
        return false;
    }

    let header_address = match pointer_address.checked_sub(
        size_of::<AllocationHeader>(),
    ) {
        Some(value) => value,
        None => return false,
    };

    let header_pointer =
        header_address as *mut AllocationHeader;

    let header = unsafe {
        header_pointer.read()
    };

    // ヘッダーの識別情報を検証する。
    if header.magic != ALLOCATION_MAGIC
        || header.requested_size != layout.size()
        || header.requested_align != layout.align()
    {
        return false;
    }

    let block_start = header.block_start;
    let block_size = header.block_size;

    if block_start % align_of::<FreeBlock>() != 0
        || block_size < size_of::<FreeBlock>()
        || block_size % align_of::<FreeBlock>() != 0
    {
        return false;
    }

    let block_end = match block_start.checked_add(block_size) {
        Some(value) => value,
        None => return false,
    };

    let header_end = match header_address.checked_add(
        size_of::<AllocationHeader>(),
    ) {
        Some(value) => value,
        None => return false,
    };

    let user_end = match pointer_address.checked_add(
        layout.size(),
    ) {
        Some(value) => value,
        None => return false,
    };

    // ヘッダーとユーザー領域が元のブロック内に収まることを確認する。
    if header_address < block_start
        || header_end > block_end
        || header_end != pointer_address
        || user_end > block_end
    {
        return false;
    }

    // 二重解放を検出できるようにヘッダーを無効化する。
    unsafe {
        (*header_pointer).magic = 0;
    }

    // 元のブロック全体をFree Listに戻す。
    insert_free_block_at(
        head,
        block_start,
        block_size,
    )
}

/// 新しい空き領域をFree Listに挿入する。
///
/// mapping::grow()で確保した領域を登録するときに使用する。
///
/// # Safety
/// - startからsizeバイトの領域が有効であること。
/// - 既存のFree Listと領域が重複していないこと。
/// - Free Listへの同時アクセスが防止されていること。
pub(super) unsafe fn insert_free_block(
    head: &mut *mut FreeBlock,
    start: u64,
    size: usize,
) -> bool {
    let start = match usize::try_from(start) {
        Ok(value) => value,
        Err(_) => return false,
    };

    unsafe {
        insert_free_block_at(head, start, size)
    }
}

/// usize形式のアドレスで空き領域を挿入する。
unsafe fn insert_free_block_at(
    head: &mut *mut FreeBlock,
    start: usize,
    size: usize,
) -> bool {
    let alignment = align_of::<FreeBlock>();

    if start % alignment != 0
        || size < size_of::<FreeBlock>()
        || size % alignment != 0
    {
        return false;
    }

    let end = match start.checked_add(size) {
        Some(value) => value,
        None => return false,
    };

    // 挿入位置を探索する。
    let mut previous: *mut FreeBlock = ptr::null_mut();
    let mut current = *head;

    while !current.is_null()
        && (current as usize) < start
    {
        previous = current;

        current = unsafe {
            (*current).next
        };
    }

    // 前のブロックとの重複を確認する。
    let previous_end = if previous.is_null() {
        None
    } else {
        let previous_start = previous as usize;

        let previous_size = unsafe {
            (*previous).size
        };

        let previous_end = match previous_start.checked_add(
            previous_size,
        ) {
            Some(value) => value,
            None => return false,
        };

        if previous_end > start {
            return false;
        }

        Some(previous_end)
    };

    // 次のブロックとの重複を確認する。
    if !current.is_null()
        && end > current as usize
    {
        return false;
    }

    let target: *mut FreeBlock;

    // 前のブロックと隣接している場合は結合する。
    if previous_end == Some(start) {
        let previous_size = unsafe {
            (*previous).size
        };

        let merged_size = match previous_size.checked_add(size) {
            Some(value) => value,
            None => return false,
        };

        unsafe {
            (*previous).size = merged_size;
        }

        target = previous;
    } else {
        // 隣接していなければ、新しいノードを作成する。
        let new_block = start as *mut FreeBlock;

        unsafe {
            new_block.write(FreeBlock {
                size,
                next: current,
            });
        }

        if previous.is_null() {
            *head = new_block;
        } else {
            unsafe {
                (*previous).next = new_block;
            }
        }

        target = new_block;
    }

    // 次のブロックとも隣接していれば結合する。
    if !current.is_null() {
        let target_start = target as usize;

        let target_size = unsafe {
            (*target).size
        };

        let target_end = match target_start.checked_add(
            target_size,
        ) {
            Some(value) => value,
            None => return false,
        };

        if target_end == current as usize {
            let current_size = unsafe {
                (*current).size
            };

            let merged_size = match target_size.checked_add(
                current_size,
            ) {
                Some(value) => value,
                None => return false,
            };

            let next = unsafe {
                (*current).next
            };

            unsafe {
                (*target).size = merged_size;
                (*target).next = next;
            }
        }
    }

    true
}
