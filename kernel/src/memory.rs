
mod allocator;
mod uefi;
mod bitmap;

const PAGE_SIZE: u64 = 4096;

pub use allocator::{
    allocate_page,
    allocate_pages,
    free_page,
    free_pages,
    init,
    statistics,
    MemoryStats,
};
