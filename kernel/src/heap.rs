mod global;
mod free_list;
mod mapping;

#[derive(Clone, Copy, Debug)]
pub enum InitError {
    AlreadyInitialized,
    InvalidRoot,
    InvalidHeapStart,
    InvalidHeapEnd,
    Pml4IndexMismatch,
    Pml4ReadFailed,
    Pml4EntryOccupied,
    PhysicalAllocationFailed,
    MapPageFailed,
    AddressOverflow,
}

pub use global::init;