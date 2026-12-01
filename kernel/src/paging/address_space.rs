
use super::{
    allocate_table,
    is_table_empty,
    is_valid_table_address,
    read_table_entry,
    write_table_entry,
    split_virtual_address,
    map_page,
    unmap_page,
    translate,
    protect_page,
    tlb,
    PageTableEntry,
    PAGE_TABLE_ENTRIES,
};



/// 独立した仮想アドレス空間。
///
/// PML4を所有し、そのアドレス空間に対する
/// マッピング操作を提供する。
///
/// 現段階では新しいカーネルマッピングやCR3切り替えは行わない。
///

const SHARED_PML4_BITMAP_WORDS: usize = 8;

/// 独立した仮想アドレス空間。
pub struct AddressSpace {
    pml4_address: u64,

    /// マッピングを継承した元のPML4。
    inherited_root: Option<u64>,

    /// 元のPML4から共有しているエントリ。
    ///
    /// 512エントリを64bit×8個で管理する。
    shared_pml4_entries: [u64; SHARED_PML4_BITMAP_WORDS],
}


impl AddressSpace {
    /// 新しいアドレス空間を作成する。
    ///
    /// PML4はゼロ初期化された物理ページで作成される。

    pub fn new() -> Option<Self> {
        let pml4_address = allocate_table()?;

        Some(Self {
            pml4_address,
            inherited_root: None,
            shared_pml4_entries: [0; SHARED_PML4_BITMAP_WORDS],
        })
    }


    /// PML4の物理アドレスを取得する。
    ///
    /// 破棄済みの場合はNone。
    pub const fn root_physical_address(&self) -> Option<u64> {
        if self.pml4_address == 0 {
            None
        } else {
            Some(self.pml4_address)
        }
    }

    /// 4KiBページをマッピングする。
    ///
    /// # Safety
    /// 元のmap_page()と同じ条件。
    pub unsafe fn map_page(
        &self,
        virtual_address: u64,
        physical_address: u64,
        entry_flags: u64,
    ) -> bool {
        if self.pml4_address == 0 {
            return false;
        }

        let indices = match split_virtual_address(virtual_address) {
            Some(indices) => indices,
            None => return false,
        };

        if self.is_shared_pml4_index(indices.pml4) {
            return false;
        }

        unsafe {
            crate::paging::map_page(
                self.pml4_address,
                virtual_address,
                physical_address,
                entry_flags,
            )
        }
    }

    /// 4KiBページのマッピングを解除する。
    ///
    /// 成功すると物理ページの先頭アドレスを返す。
    ///
    /// # Safety
    /// 元のunmap_page()と同じ条件。
    pub unsafe fn unmap_page(
        &self,
        virtual_address: u64,
    ) -> Option<u64> {
        if self.pml4_address == 0 {
            return None;
        }

        let indices = split_virtual_address(virtual_address)?;

        if self.is_shared_pml4_index(indices.pml4) {
            return None;
        }

        unsafe {
            crate::paging::unmap_page(
                self.pml4_address,
                virtual_address,
            )
        }
    }

    /// 仮想アドレスを物理アドレスに変換する。
    ///
    /// # Safety
    /// 元のtranslate()と同じ条件。
    pub unsafe fn translate(
        &self,
        virtual_address: u64,
    ) -> Option<u64> {
        if self.pml4_address == 0 {
            return None;
        }

        unsafe {
            crate::paging::translate(
                self.pml4_address,
                virtual_address,
            )
        }
    }

    /// 既存ページのアクセス権限を変更する。
    ///
    /// # Safety
    /// 元のprotect_page()と同じ条件。
    pub unsafe fn protect_page(
        &self,
        virtual_address: u64,
        entry_flags: u64,
    ) -> bool {
        if self.pml4_address == 0 {
            return false;
        }

        let indices = match split_virtual_address(virtual_address) {
            Some(indices) => indices,
            None => return false,
        };

        if self.is_shared_pml4_index(indices.pml4) {
            return false;
        }

        unsafe {
            crate::paging::protect_page(
                self.pml4_address,
                virtual_address,
                entry_flags,
            )
        }
    }



    /// アドレス空間を破棄する。
    ///
    /// 共有している下位ページテーブルは解放しない。
    ///
    /// # Safety
    /// このアドレス空間をどのCPUも使用していないこと。
    /// また、継承元のページテーブルが有効であること。
    pub unsafe fn destroy(&mut self) -> bool {
        if self.pml4_address == 0 {
            return false;
        }

        let pml4_address = self.pml4_address;

        // 現在使用中のアドレス空間は破棄できない。
        if unsafe {
            tlb::current_pml4_address()
        } == pml4_address
        {
            return false;
        }

        if let Some(source_address) = self.inherited_root {
            if !is_valid_table_address(source_address) {
                return false;
            }

            for index in 0..PAGE_TABLE_ENTRIES {
                let current_entry = match unsafe {
                    read_table_entry(pml4_address, index)
                } {
                    Some(entry) => entry,
                    None => return false,
                };

                if self.is_shared_pml4_index(index) {
                    // 共有エントリは継承元と一致する必要がある。
                    let source_entry = match unsafe {
                        read_table_entry(source_address, index)
                    } {
                        Some(entry) => entry,
                        None => return false,
                    };

                    if current_entry != source_entry {
                        return false;
                    }
                } else {
                    // 自分が作成したエントリは空でなければならない。
                    if !current_entry.is_empty() {
                        return false;
                    }
                }
            }
        } else {
            // マッピングを継承していない場合は全体が空であること。
            if !unsafe {
                is_table_empty(pml4_address)
            } {
                return false;
            }
        }

        if !crate::memory::free_page(pml4_address) {
            return false;
        }

        self.pml4_address = 0;
        self.inherited_root = None;
        self.shared_pml4_entries = [0; SHARED_PML4_BITMAP_WORDS];

        true
    }



    /// 指定したPML4エントリが共有対象か確認する。
    fn is_shared_pml4_index(&self, index: usize) -> bool {
        if index >= PAGE_TABLE_ENTRIES {
            return true;
        }

        let word = index / 64;
        let bit = index % 64;

        self.shared_pml4_entries[word] & (1u64 << bit) != 0
    }


    /// 現在CPUが使用しているPML4のマッピングを継承する。
    ///
    /// PML4の512エントリをコピーする。
    /// 下位のページテーブルはコピーせず共有する。
    ///
    /// 継承されたPML4エントリは、このAddressSpaceから
    /// map_page / unmap_page / protect_pageで変更できない。
    ///
    /// # Safety
    /// - 現在のCR3が有効なPML4を指していること。
    /// - 現在のページテーブルと下位テーブルが有効であること。
    /// - 継承元のページテーブルを、このAddressSpaceの使用中に
    ///   解放・破壊しないこと。
    pub unsafe fn inherit_current_mappings(&mut self) -> bool {
        if self.pml4_address == 0
            || self.inherited_root.is_some()
        {
            return false;
        }

        // コピー先が空であることを確認。
        if !unsafe {
            is_table_empty(self.pml4_address)
        } {
            return false;
        }

        // 現在使用中のPML4を取得。
        let source_address = unsafe {
            tlb::current_pml4_address()
        };

        if !is_valid_table_address(source_address)
            || source_address == self.pml4_address
        {
            return false;
        }

        let mut shared_entries = [0u64; SHARED_PML4_BITMAP_WORDS];

        // 512個のPML4エントリをコピーする。
        for index in 0..PAGE_TABLE_ENTRIES {
            let entry = match unsafe {
                read_table_entry(source_address, index)
            } {
                Some(entry) => entry,
                None => {
                    // 途中までコピーしたエントリを消去する。
                    for clear_index in 0..index {
                        let _ = unsafe {
                            write_table_entry(
                                self.pml4_address,
                                clear_index,
                                PageTableEntry::EMPTY,
                            )
                        };
                    }

                    return false;
                }
            };

            if !unsafe {
                write_table_entry(
                    self.pml4_address,
                    index,
                    entry,
                )
            } {
                for clear_index in 0..=index {
                    let _ = unsafe {
                        write_table_entry(
                            self.pml4_address,
                            clear_index,
                            PageTableEntry::EMPTY,
                        )
                    };
                }

                return false;
            }

            // 空でないエントリを共有対象として記録する。
            if !entry.is_empty() {
                shared_entries[index / 64] |=
                    1u64 << (index % 64);
            }
        }

        self.shared_pml4_entries = shared_entries;
        self.inherited_root = Some(source_address);

        true
    }


    /// このアドレス空間をCPUで有効化する。
    ///
    /// 戻り値は切り替え前のCR3の生の値。
    ///
    /// inherit_current_mappings()を実行したAddressSpaceのみ
    /// 有効化できる。
    ///
    /// # Safety
    /// - 継承元のマッピングが有効であること。
    /// - カーネルコードやスタックなどがマッピングされていること。
    /// - 他のCPUが競合するアドレス空間切り替えを行わないこと。
    pub unsafe fn activate(&self) -> Option<u64> {
        if self.pml4_address == 0
            || self.inherited_root.is_none()
        {
            return None;
        }

        unsafe {
            tlb::switch_to(self.pml4_address)
        }
    }



}
