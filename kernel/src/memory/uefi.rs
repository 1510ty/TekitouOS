
use core::mem::size_of;
use core::ptr::read_unaligned;

use super::PAGE_SIZE;

pub(super) const EFI_CONVENTIONAL_MEMORY: u32 = 7;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct EfiMemoryDescriptor {
    pub(super) memory_type: u32,
    pub(super) _padding: u32,
    pub(super) physical_start: u64,
    pub(super) virtual_start: u64,
    pub(super) number_of_pages: u64,
    pub(super) attribute: u64,
}

#[derive(Clone, Copy)]
pub(super) struct MemoryMapState {
    pub(super) base: u64,
    pub(super) size: usize,
    pub(super) descriptor_size: usize,
    pub(super) descriptor_count: usize,
    pub(super) initialized: bool,
}

static mut MEMORY_MAP: MemoryMapState = MemoryMapState {
    base: 0,
    size: 0,
    descriptor_size: 0,
    descriptor_count: 0,
    initialized: false,
};

/// UEFI Memory Mapを検証して初期化する。
pub(super) fn init(info: &crate::BootInfo) -> bool {
    if info.memory_map == 0
        || info.memory_map_size == 0
        || info.memory_map_descriptor_size == 0
        || info.memory_map_descriptor_version != 1
        || info.memory_map
        .checked_add(info.memory_map_size)
        .is_none()
    {
        return false;
    }

    let map_size = match usize::try_from(info.memory_map_size) {
        Ok(size) => size,
        Err(_) => return false,
    };

    let descriptor_size =
        match usize::try_from(info.memory_map_descriptor_size) {
            Ok(size) => size,
            Err(_) => return false,
        };

    if descriptor_size < size_of::<EfiMemoryDescriptor>()
        || map_size % descriptor_size != 0
    {
        return false;
    }

    let descriptor_count = map_size / descriptor_size;

    if descriptor_count == 0 {
        return false;
    }

    // 全Descriptorを検査する。
    for index in 0..descriptor_count {
        let descriptor = match read_descriptor(
            info.memory_map,
            descriptor_size,
            index,
        ) {
            Some(descriptor) => descriptor,
            None => return false,
        };

        // メモリ領域のサイズ計算がオーバーフローしないことを確認。
        if descriptor
            .number_of_pages
            .checked_mul(PAGE_SIZE)
            .and_then(|size| descriptor.physical_start.checked_add(size))
            .is_none()
        {
            return false;
        }
    }

    unsafe {
        core::ptr::write_volatile(
            core::ptr::addr_of_mut!(MEMORY_MAP),
            MemoryMapState {
                base: info.memory_map,
                size: map_size,
                descriptor_size,
                descriptor_count,
                initialized: true,
            },
        );
    }

    true
}

/// 現在のMemory Map状態を取得する。
pub(super) fn state() -> MemoryMapState {
    unsafe {
        core::ptr::read_volatile(
            core::ptr::addr_of!(MEMORY_MAP),
        )
    }
}

/// 指定されたDescriptorを読み込む。
pub(super) fn read_descriptor(
    base: u64,
    descriptor_size: usize,
    index: usize,
) -> Option<EfiMemoryDescriptor> {
    let offset = index.checked_mul(descriptor_size)?;
    let offset = u64::try_from(offset).ok()?;

    let address = base.checked_add(offset)?;

    let pointer = usize::try_from(address).ok()?
        as *const EfiMemoryDescriptor;

    Some(unsafe {
        read_unaligned(pointer)
    })
}