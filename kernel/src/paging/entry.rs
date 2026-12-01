
use core::mem::{align_of, size_of};
use core::ptr::{read_volatile, write_volatile};

use super::{
    PAGE_SIZE,
    PAGE_TABLE_ENTRIES,
    PAGE_ADDRESS_MASK,
    ENTRY_FLAGS_MASK,
};

/// ページテーブルエントリのフラグ
pub mod flags {
    pub const PRESENT: u64       = 1 << 0;
    pub const WRITABLE: u64      = 1 << 1;
    pub const USER: u64          = 1 << 2;
    pub const WRITE_THROUGH: u64 = 1 << 3;
    pub const CACHE_DISABLE: u64 = 1 << 4;
    pub const ACCESSED: u64      = 1 << 5;
    pub const DIRTY: u64         = 1 << 6;
    pub const HUGE_PAGE: u64     = 1 << 7;
    pub const GLOBAL: u64        = 1 << 8;
    pub const NO_EXECUTE: u64    = 1 << 63;
}

/// 64bitのページテーブルエントリ
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageTableEntry(u64);

impl PageTableEntry {
    pub const EMPTY: Self = Self(0);

    /// 生の64bit値から生成する。
    pub const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    /// 物理アドレスとフラグから生成する。
    pub fn new(physical_address: u64, entry_flags: u64) -> Option<Self> {
        if physical_address % PAGE_SIZE != 0
            || physical_address & !PAGE_ADDRESS_MASK != 0
            || entry_flags & !ENTRY_FLAGS_MASK != 0
        {
            return None;
        }

        Some(Self(physical_address | entry_flags))
    }

    /// エントリの生の値を取得する。
    pub const fn raw(self) -> u64 {
        self.0
    }

    /// 対応する物理アドレスを取得する。
    pub const fn physical_address(self) -> u64 {
        self.0 & PAGE_ADDRESS_MASK
    }

    /// エントリのフラグを取得する。
    pub const fn entry_flags(self) -> u64 {
        self.0 & !PAGE_ADDRESS_MASK
    }

    /// Presentフラグを確認する。
    pub const fn is_present(self) -> bool {
        self.0 & flags::PRESENT != 0
    }

    /// Writableフラグを確認する。
    pub const fn is_writable(self) -> bool {
        self.0 & flags::WRITABLE != 0
    }

    /// Userフラグを確認する。
    pub const fn is_user_accessible(self) -> bool {
        self.0 & flags::USER != 0
    }

    /// NXフラグを確認する。
    pub const fn is_no_execute(self) -> bool {
        self.0 & flags::NO_EXECUTE != 0
    }

    /// 空のエントリか確認する。
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// 4KiBのページテーブル。
///
/// 512個の64bitエントリを持つ。
#[repr(C, align(4096))]
pub struct PageTable {
    entries: [PageTableEntry; PAGE_TABLE_ENTRIES],
}

impl PageTable {
    /// 空のページテーブルを生成する。
    pub const fn new() -> Self {
        Self {
            entries: [PageTableEntry::EMPTY; PAGE_TABLE_ENTRIES],
        }
    }

    /// 指定したインデックスのエントリを取得する。
    pub fn get(&self, index: usize) -> Option<PageTableEntry> {
        if index >= PAGE_TABLE_ENTRIES {
            return None;
        }

        Some(unsafe {
            read_volatile(self.entries.as_ptr().add(index))
        })
    }

    /// 指定したインデックスにエントリを設定する。
    pub fn set(&mut self, index: usize, entry: PageTableEntry) -> bool {
        if index >= PAGE_TABLE_ENTRIES {
            return false;
        }

        unsafe {
            write_volatile(
                self.entries.as_mut_ptr().add(index),
                entry,
            );
        }

        true
    }

    /// 指定したエントリを空にする。
    pub fn clear(&mut self, index: usize) -> bool {
        self.set(index, PageTableEntry::EMPTY)
    }
}

// ページテーブルのサイズとアライメントが4KiBであることを保証する。
const _: [(); PAGE_SIZE as usize] = [(); size_of::<PageTable>()];
const _: [(); PAGE_SIZE as usize] = [(); align_of::<PageTable>()];
