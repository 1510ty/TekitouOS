
const PAGE_SIZE: u64 = 4096;
const TEST_VIRTUAL_ADDRESS: u64 = 0x0000_4000_0000_0000;

/// ページング関連のセルフテスト。
pub fn run() {
    test_page_table_allocation();
    test_basic_mapping();
    test_page_protection();
    test_tlb();
    test_address_space();
    test_address_space_inheritance();
}

/// ページテーブルが正しく確保・初期化されるか確認する。
fn test_page_table_allocation() {
    let address = crate::paging::allocate_table()
        .expect("Failed to allocate page table");

    assert_eq!(address % PAGE_SIZE, 0);

    {
        let table = unsafe {
            &*(address as usize
                as *const crate::paging::PageTable)
        };

        // 512エントリすべてが空であることを確認。
        for index in 0..512 {
            assert!(
                table.get(index).unwrap().is_empty(),
                "Page table entry was not zeroed"
            );
        }
    }

    assert!(
        crate::memory::free_page(address),
        "Failed to free page table"
    );
}

/// 低レベルAPIによるマッピング・変換・解除を確認する。
fn test_basic_mapping() {
    let pml4 = crate::paging::allocate_table()
        .expect("Failed to allocate PML4");

    let physical = crate::memory::allocate_page()
        .expect("Failed to allocate physical page");

    assert!(unsafe {
        crate::paging::map_page(
            pml4,
            TEST_VIRTUAL_ADDRESS,
            physical,
            crate::paging::flags::WRITABLE,
        )
    });

    // ページ先頭の変換。
    assert_eq!(
        unsafe {
            crate::paging::translate(
                pml4,
                TEST_VIRTUAL_ADDRESS,
            )
        },
        Some(physical)
    );

    // ページ内オフセットの変換。
    assert_eq!(
        unsafe {
            crate::paging::translate(
                pml4,
                TEST_VIRTUAL_ADDRESS + 123,
            )
        },
        Some(physical + 123)
    );

    // 隣接する未マッピング領域。
    assert_eq!(
        unsafe {
            crate::paging::translate(
                pml4,
                TEST_VIRTUAL_ADDRESS + PAGE_SIZE,
            )
        },
        None
    );

    // マッピング解除。
    assert_eq!(
        unsafe {
            crate::paging::unmap_page(
                pml4,
                TEST_VIRTUAL_ADDRESS,
            )
        },
        Some(physical)
    );

    // 解除後は変換できない。
    assert_eq!(
        unsafe {
            crate::paging::translate(
                pml4,
                TEST_VIRTUAL_ADDRESS,
            )
        },
        None
    );

    // 二重解除は失敗する。
    assert_eq!(
        unsafe {
            crate::paging::unmap_page(
                pml4,
                TEST_VIRTUAL_ADDRESS,
            )
        },
        None
    );

    // マッピング先とPML4を解放。
    // 空になった下位テーブルはunmap_page()が回収済み。
    assert!(crate::memory::free_page(physical));
    assert!(crate::memory::free_page(pml4));
}

/// ページのアクセス権限を変更できるか確認する。
fn test_page_protection() {
    let pml4 = crate::paging::allocate_table()
        .expect("Failed to allocate PML4");

    let physical = crate::memory::allocate_page()
        .expect("Failed to allocate physical page");

    // Writableでマッピング。
    assert!(unsafe {
        crate::paging::map_page(
            pml4,
            TEST_VIRTUAL_ADDRESS,
            physical,
            crate::paging::flags::WRITABLE,
        )
    });

    // Supervisor専用・読み取り専用。
    assert!(unsafe {
        crate::paging::protect_page(
            pml4,
            TEST_VIRTUAL_ADDRESS,
            0,
        )
    });

    // Userアクセス可能に変更。
    assert!(unsafe {
        crate::paging::protect_page(
            pml4,
            TEST_VIRTUAL_ADDRESS,
            crate::paging::flags::USER,
        )
    });

    // 物理アドレスが変わっていないことを確認。
    assert_eq!(
        unsafe {
            crate::paging::translate(
                pml4,
                TEST_VIRTUAL_ADDRESS,
            )
        },
        Some(physical)
    );

    // マッピング解除。
    assert_eq!(
        unsafe {
            crate::paging::unmap_page(
                pml4,
                TEST_VIRTUAL_ADDRESS,
            )
        },
        Some(physical)
    );

    assert!(crate::memory::free_page(physical));
    assert!(crate::memory::free_page(pml4));
}

/// TLB操作が実行できるか確認する。
fn test_tlb() {
    unsafe {
        crate::paging::tlb::flush_current();

        assert!(
            crate::paging::tlb::invalidate_page(
                TEST_VIRTUAL_ADDRESS,
            ),
            "TLB invalidation failed"
        );
    }
}

/// AddressSpaceの基本操作を確認する。
fn test_address_space() {
    let mut address_space =
        crate::paging::AddressSpace::new()
            .expect("Failed to create address space");

    let physical = crate::memory::allocate_page()
        .expect("Failed to allocate physical page");

    // マッピング。
    assert!(unsafe {
        address_space.map_page(
            TEST_VIRTUAL_ADDRESS,
            physical,
            crate::paging::flags::WRITABLE,
        )
    });

    // アドレス変換。
    assert_eq!(
        unsafe {
            address_space.translate(
                TEST_VIRTUAL_ADDRESS,
            )
        },
        Some(physical)
    );

    // アクセス権限変更。
    assert!(unsafe {
        address_space.protect_page(
            TEST_VIRTUAL_ADDRESS,
            crate::paging::flags::USER,
        )
    });

    // マッピング解除。
    assert_eq!(
        unsafe {
            address_space.unmap_page(
                TEST_VIRTUAL_ADDRESS,
            )
        },
        Some(physical)
    );

    // 解除後は変換できない。
    assert_eq!(
        unsafe {
            address_space.translate(
                TEST_VIRTUAL_ADDRESS,
            )
        },
        None
    );

    // 空になったアドレス空間を破棄。
    assert!(unsafe {
        address_space.destroy()
    });

    assert!(
        crate::memory::free_page(physical)
    );
}

/// 現在のマッピングを継承し、CR3を切り替えられるか確認する。
fn test_address_space_inheritance() {
    let mut address_space =
        crate::paging::AddressSpace::new()
            .expect("Failed to create address space");

    // 現在のCR3を保存。
    let original_root = unsafe {
        crate::paging::tlb::current_pml4_address()
    };

    // 現在のカーネルマッピングを継承。
    assert!(unsafe {
        address_space.inherit_current_mappings()
    });

    let physical = crate::memory::allocate_page()
        .expect("Failed to allocate physical page");

    // 新しいアドレス空間にマッピング。
    assert!(unsafe {
        address_space.map_page(
            TEST_VIRTUAL_ADDRESS,
            physical,
            crate::paging::flags::WRITABLE,
        )
    });

    // ソフトウェア上のアドレス変換。
    assert_eq!(
        unsafe {
            address_space.translate(
                TEST_VIRTUAL_ADDRESS,
            )
        },
        Some(physical)
    );

    // 新しいPML4へ切り替える。
    let previous_cr3 = unsafe {
        address_space.activate()
            .expect("Failed to activate address space")
    };

    // CR3が切り替わったことを確認。
    assert_eq!(
        unsafe {
            crate::paging::tlb::current_pml4_address()
        },
        address_space.root_physical_address().unwrap()
    );

    // 実際に仮想アドレスから読み書きする。
    let pointer =
        TEST_VIRTUAL_ADDRESS as usize as *mut u64;

    unsafe {
        core::ptr::write_volatile(
            pointer,
            0x1234_5678_9ABC_DEF0,
        );
    }

    let value = unsafe {
        core::ptr::read_volatile(pointer)
    };

    assert_eq!(value, 0x1234_5678_9ABC_DEF0);

    // 元のCR3へ戻す。
    assert!(unsafe {
        crate::paging::tlb::restore_cr3(previous_cr3)
    });

    // 元のPML4に戻ったことを確認。
    assert_eq!(
        unsafe {
            crate::paging::tlb::current_pml4_address()
        },
        original_root
    );

    // マッピング解除。
    assert_eq!(
        unsafe {
            address_space.unmap_page(
                TEST_VIRTUAL_ADDRESS,
            )
        },
        Some(physical)
    );

    // AddressSpaceを破棄。
    assert!(unsafe {
        address_space.destroy()
    });

    assert!(
        crate::memory::free_page(physical)
    );
}
