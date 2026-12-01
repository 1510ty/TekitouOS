
const PAGE_SIZE: u64 = 4096;

const STRESS_ALLOCATION_COUNT: usize = 2048;

// テスト用の記録領域。
// カーネルスタックを圧迫しないよう静的領域に置く。
static mut STRESS_ADDRESSES: [u64; STRESS_ALLOCATION_COUNT] =
    [0; STRESS_ALLOCATION_COUNT];

static mut STRESS_PAGE_COUNTS: [u8; STRESS_ALLOCATION_COUNT] =
    [0; STRESS_ALLOCATION_COUNT];

static mut STRESS_ORDER: [usize; STRESS_ALLOCATION_COUNT] =
    [0; STRESS_ALLOCATION_COUNT];

/// 物理メモリ管理のセルフテスト。
pub fn run() {
    // 1ページ確保
    let first = crate::memory::allocate_page()
        .expect("Failed to allocate first page");

    // 4ページ連続確保
    let second = crate::memory::allocate_pages(4)
        .expect("Failed to allocate four pages");

    // アドレスのアラインメントを確認
    assert_eq!(first % PAGE_SIZE, 0);
    assert_eq!(second % PAGE_SIZE, 0);

    // 確保領域が重複していないことを確認
    let first_end = first
        .checked_add(PAGE_SIZE)
        .expect("First allocation address overflow");

    let second_end = second
        .checked_add(PAGE_SIZE * 4)
        .expect("Second allocation address overflow");

    assert!(
        first_end <= second || second_end <= first,
        "Physical memory allocations overlap"
    );

    // 確保直後のメモリがゼロ初期化されていることを確認
    let first_pointer = first as usize as *const u8;

    let first_bytes = unsafe {
        core::slice::from_raw_parts(
            first_pointer,
            PAGE_SIZE as usize,
        )
    };

    assert!(
        first_bytes.iter().all(|&byte| byte == 0),
        "Allocated page was not zeroed"
    );

    // 部分解放が拒否されることを確認
    assert!(
        !crate::memory::free_pages(second, 3),
        "Partial deallocation was accepted"
    );

    // 複数ページ確保領域を1ページとして解放できないことを確認
    assert!(
        !crate::memory::free_page(second),
        "Incorrect deallocation was accepted"
    );

    // 解放
    assert!(crate::memory::free_page(first));
    assert!(crate::memory::free_pages(second, 4));

    // 二重解放が拒否されることを確認
    assert!(
        !crate::memory::free_page(first),
        "Double deallocation was accepted"
    );

    // 解放したページを再確保
    let reused = crate::memory::allocate_page()
        .expect("Failed to reallocate released page");

    // 同じアドレスが再利用されることを確認
    assert_eq!(
        reused,
        first,
        "Released page was not reused"
    );

    // 再確保したページも解放
    assert!(crate::memory::free_page(reused));

    test_allocator_stress();
}


/// 再現可能な疑似乱数を生成する。
fn next_random(state: &mut u64) -> u64 {
    let mut value = *state;

    value ^= value << 13;
    value ^= value >> 7;
    value ^= value << 17;

    *state = value;

    value
}

/// 2つの物理メモリ領域が重複しているか確認する。
fn ranges_overlap(
    first: u64,
    first_pages: usize,
    second: u64,
    second_pages: usize,
) -> bool {
    let first_size =
        (first_pages as u64) * PAGE_SIZE;

    let second_size =
        (second_pages as u64) * PAGE_SIZE;

    let first_end = first
        .checked_add(first_size)
        .expect("First range overflow");

    let second_end = second
        .checked_add(second_size)
        .expect("Second range overflow");

    first < second_end && second < first_end
}


/// 物理メモリアロケータの負荷テスト。
fn test_allocator_stress() {
    let baseline = crate::memory::statistics()
        .expect("Failed to get baseline memory statistics");

    let addresses =
        unsafe {core::ptr::addr_of_mut!(STRESS_ADDRESSES).cast::<u64>()};

    let page_counts =
        unsafe {core::ptr::addr_of_mut!(STRESS_PAGE_COUNTS).cast::<u8>()};

    let order =
        unsafe {core::ptr::addr_of_mut!(STRESS_ORDER).cast::<usize>()};

    let mut random_state = 0x1510_2026_DA7A_5EEDu64;
    let mut total_requested_pages = 0u64;



    // ----------------------------------------------
    // 1. 大量確保
    // ----------------------------------------------

    for index in 0..STRESS_ALLOCATION_COUNT {
        // 1～4ページをランダムに選択する。
        let page_count =
            (next_random(&mut random_state) % 4 + 1) as usize;

        let address = crate::memory::allocate_pages(page_count)
            .expect("Stress allocation failed");


        assert_eq!(
            address % PAGE_SIZE,
            0,
            "Unaligned allocation"
        );

        // これまでに確保した領域との重複を確認。
        for previous in 0..index {
            let previous_address = unsafe {
                addresses.add(previous).read()
            };

            let previous_pages = unsafe {
                page_counts.add(previous).read()
            } as usize;

            assert!(
                !ranges_overlap(
                    address,
                    page_count,
                    previous_address,
                    previous_pages,
                ),
                "Overlapping allocations detected"
            );
        }

        // 確保した領域がゼロ初期化されているか確認。
        let byte_count =
            page_count * PAGE_SIZE as usize;

        let memory = unsafe {
            core::slice::from_raw_parts(
                address as usize as *const u8,
                byte_count,
            )
        };


        assert!(
            memory.iter().all(|&byte| byte == 0),
            "Allocated memory was not zeroed"
        );

        // 確保情報を保存。
        unsafe {
            addresses.add(index).write(address);
            page_counts.add(index).write(page_count as u8);
        }


        total_requested_pages =
            total_requested_pages.checked_add(page_count as u64)
                .expect("Page count overflow");

        // 後でシャッフルするための初期順序。
        unsafe {
            order.add(index).write(index);
        }

    }



    // 確保後の統計値を確認。
    let allocated_stats = crate::memory::statistics()
        .expect("Failed to get allocation statistics");

    let expected_allocated = baseline.allocated_pages
        .checked_add(total_requested_pages)
        .expect("Allocated page count overflow");

    assert_eq!(
        allocated_stats.allocated_pages,
        expected_allocated,
        "Allocated page statistics mismatch"
    );

    // ----------------------------------------------
    // 2. 解放済み領域の再利用
    // ----------------------------------------------

    let reuse_index = STRESS_ALLOCATION_COUNT / 2;

    let old_address = unsafe {
        addresses.add(reuse_index).read()
    };

    let reuse_pages = unsafe {
        page_counts.add(reuse_index).read()
    } as usize;

    assert!(
        crate::memory::free_pages(old_address, reuse_pages),
        "Failed to free page for reuse test"
    );

    unsafe {
        addresses.add(reuse_index).write(0);
    }

    // 解放後、同じページ数を再確保できることを確認。
    // 断片化によって別の空き領域が選ばれる場合も許容する。
    let reused_address =
        crate::memory::allocate_pages(reuse_pages)
            .expect("Failed to allocate pages after deallocation");

    assert_eq!(
        reused_address % PAGE_SIZE,
        0,
        "Reused allocation is unaligned"
    );

    // ほかの確保済み領域と重複していないことを確認。
    for previous in 0..STRESS_ALLOCATION_COUNT {
        if previous == reuse_index {
            continue;
        }

        let previous_address = unsafe {
            addresses.add(previous).read()
        };

        let previous_pages = unsafe {
            page_counts.add(previous).read()
        } as usize;

        assert!(
            !ranges_overlap(
                reused_address,
                reuse_pages,
                previous_address,
                previous_pages,
            ),
            "Reused allocation overlaps another allocation"
        );
    }

    // ゼロ初期化も確認。
    let reused_bytes = reuse_pages * PAGE_SIZE as usize;

    let reused_memory = unsafe {
        core::slice::from_raw_parts(
            reused_address as usize as *const u8,
            reused_bytes,
        )
    };

    assert!(
        reused_memory.iter().all(|&byte| byte == 0),
        "Reused allocation was not zeroed"
    );

    unsafe {
        addresses.add(reuse_index).write(reused_address);
    }

    // ----------------------------------------------
    // 3. 解放順序をシャッフル
    // ----------------------------------------------

    for index in (1..STRESS_ALLOCATION_COUNT).rev() {
        let swap_index = (
            next_random(&mut random_state)
                % (index as u64 + 1)
        ) as usize;

        unsafe {
            core::ptr::swap(
                order.add(index),
                order.add(swap_index),
            );
        }
    }

    // ----------------------------------------------
    // 4. ランダムな順番で全領域を解放
    // ----------------------------------------------

    for index in 0..STRESS_ALLOCATION_COUNT {
        let allocation_index = unsafe {
            order.add(index).read()
        };

        let address = unsafe {
            addresses.add(allocation_index).read()
        };

        let page_count = unsafe {
            page_counts.add(allocation_index).read()
        } as usize;

        assert!(
            address != 0,
            "Invalid allocation record"
        );

        assert!(
            crate::memory::free_pages(address, page_count),
            "Failed to free allocation"
        );

        unsafe {
            addresses.add(allocation_index).write(0);
        }
    }

    // ----------------------------------------------
    // 5. 統計値が元に戻ったか確認
    // ----------------------------------------------

    let final_stats = crate::memory::statistics()
        .expect("Failed to get final memory statistics");

    assert_eq!(
        final_stats.total_pages,
        baseline.total_pages,
        "Total page count changed"
    );

    assert_eq!(
        final_stats.allocated_pages,
        baseline.allocated_pages,
        "Allocated pages did not return to baseline"
    );

    assert_eq!(
        final_stats.free_pages,
        baseline.free_pages,
        "Free pages did not return to baseline"
    );
}
