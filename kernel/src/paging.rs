mod entry;
mod address;
mod table;
mod mapping;
pub(crate) mod tlb;
mod address_space;
pub mod change_pml4;

pub(crate) use crate::paging::mapping::protect_page;
pub(crate) use crate::paging::mapping::translate;
pub(crate) use crate::paging::mapping::unmap_page;
pub(crate) use crate::paging::mapping::map_page;
pub(crate) use crate::paging::address::split_virtual_address;
pub(crate) use crate::paging::entry::{PageTable, PageTableEntry, flags};
pub(crate) use crate::paging::table::{allocate_table, is_table_empty, is_valid_table_address, read_table_entry, try_reclaim_empty_table, write_table_entry};
use core::mem::{align_of, size_of};

pub use address_space::AddressSpace;

const PAGE_SIZE: u64 = 4096;
const PAGE_TABLE_ENTRIES: usize = 512;

const PAGE_ADDRESS_MASK: u64 = 0x000F_FFFF_FFFF_F000;
const ENTRY_FLAGS_MASK: u64 = 0x0000_0000_0000_0FFF | (1 << 63);

// ページテーブルのサイズとアライメントが4KiBであることを保証する。
const _: [(); PAGE_SIZE as usize] = [(); size_of::<PageTable>()];
const _: [(); PAGE_SIZE as usize] = [(); align_of::<PageTable>()];

const PAGE_PROTECTION_FLAGS: u64 =
    flags::WRITABLE
        | flags::USER
        | flags::NO_EXECUTE;
