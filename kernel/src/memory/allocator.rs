
use core::hint::spin_loop;
use core::mem::{align_of, size_of};
use core::sync::atomic::{AtomicBool, Ordering};

use super::bitmap;

const PAGE_SIZE: u64 = super::PAGE_SIZE;
const PAGE_SIZE_USIZE: usize = PAGE_SIZE as usize;

#[derive(Clone, Copy, Debug)]
pub struct MemoryStats {
    /// UEFI Conventional Memoryの領域数
    pub conventional_regions: u64,

    /// アロケータが管理する総ページ数
    pub total_pages: u64,

    /// 使用中のページ数（管理用ページを含む）
    pub allocated_pages: u64,

    /// 現在空いているページ数
    pub free_pages: u64,

    /// 管理対象の総メモリ容量
    pub total_bytes: u64,

    /// 使用中のメモリ容量
    pub allocated_bytes: u64,

    /// 空きメモリ容量
    pub free_bytes: u64,
}

/// 1つのConventional Memory領域を管理する情報。
///
/// この構造体自体もビットマップと同じ管理領域に置く。
#[derive(Clone, Copy)]
struct RegionInfo {
    physical_start: u64,
    page_count: usize,
    bitmap_bytes: usize,

    // 各ビットマップの物理アドレス。
    // 現在のカーネルは物理アドレスを直接参照できる前提。
    used_bitmap: usize,
    start_bitmap: usize,
    end_bitmap: usize,
}

#[derive(Clone, Copy)]
struct AllocatorState {
    regions: usize,
    region_count: usize,
    initialized: bool,
}

static mut ALLOCATOR_STATE: AllocatorState = AllocatorState {
    regions: 0,
    region_count: 0,
    initialized: false,
};

// アロケータ内部のデータを保護するロック。
static ALLOCATOR_LOCK: AtomicBool = AtomicBool::new(false);

struct AllocationGuard;

fn acquire_allocator_lock() -> AllocationGuard {
    while ALLOCATOR_LOCK
        .compare_exchange_weak(
            false,
            true,
            Ordering::Acquire,
            Ordering::Relaxed,
        )
        .is_err()
    {
        spin_loop();
    }

    AllocationGuard
}

impl Drop for AllocationGuard {
    fn drop(&mut self) {
        ALLOCATOR_LOCK.store(false, Ordering::Release);
    }
}

fn read_allocator_state() -> AllocatorState {
    unsafe {
        core::ptr::read_volatile(
            core::ptr::addr_of!(ALLOCATOR_STATE),
        )
    }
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

/// ビットマップ管理領域に必要なサイズを計算する。
///
/// RegionInfo 配列と、各領域の Used / Start / End を含む。
fn calculate_metadata_layout(
    map_base: u64,
    descriptor_size: usize,
    descriptor_count: usize,
) -> Option<(usize, usize)> {
    let mut region_count = 0usize;
    let mut bitmap_storage_bytes = 0usize;

    for index in 0..descriptor_count {
        let descriptor = super::uefi::read_descriptor(
            map_base,
            descriptor_size,
            index,
        )?;

        if descriptor.memory_type
            != super::uefi::EFI_CONVENTIONAL_MEMORY
        {
            continue;
        }

        if descriptor.number_of_pages == 0
            || descriptor.physical_start % PAGE_SIZE != 0
        {
            return None;
        }

        let page_count =
            usize::try_from(descriptor.number_of_pages).ok()?;

        let bytes = bitmap::byte_size(page_count)?;

        let region_storage = bytes.checked_mul(3)?;

        bitmap_storage_bytes = bitmap_storage_bytes
            .checked_add(region_storage)?;

        region_count = region_count.checked_add(1)?;
    }

    if region_count == 0 {
        return None;
    }

    let region_table_bytes =
        size_of::<RegionInfo>().checked_mul(region_count)?;

    let bitmap_offset = align_up(
        region_table_bytes,
        align_of::<u64>(),
    )?;

    let metadata_bytes =
        bitmap_offset.checked_add(bitmap_storage_bytes)?;

    let metadata_pages = metadata_bytes
        .checked_add(PAGE_SIZE_USIZE - 1)?
        / PAGE_SIZE_USIZE;

    if metadata_pages == 0 {
        return None;
    }

    Some((region_count, metadata_pages))
}

/// UEFIメモリマップから管理領域の置き場所を探す。
///
/// アロケータ初期化前なので、ここではビットマップを使わない。
fn find_metadata_start(
    map_base: u64,
    descriptor_size: usize,
    descriptor_count: usize,
    required_pages: usize,
) -> Option<u64> {
    for index in 0..descriptor_count {
        let descriptor = super::uefi::read_descriptor(
            map_base,
            descriptor_size,
            index,
        )?;

        if descriptor.memory_type
            != super::uefi::EFI_CONVENTIONAL_MEMORY
        {
            continue;
        }

        let page_count =
            usize::try_from(descriptor.number_of_pages).ok()?;

        // 物理アドレス0のページは予約する。
        let reserved_prefix =
            usize::from(descriptor.physical_start == 0);

        let required_total =
            reserved_prefix.checked_add(required_pages)?;

        if page_count < required_total {
            continue;
        }

        let offset = (reserved_prefix as u64)
            .checked_mul(PAGE_SIZE)?;

        return descriptor.physical_start.checked_add(offset);
    }

    None
}

/// ビットマップと領域情報を管理領域内に構築する。
fn build_regions(
    map_base: u64,
    descriptor_size: usize,
    descriptor_count: usize,
    region_count: usize,
    metadata_start: u64,
    metadata_pages: usize,
) -> Option<AllocatorState> {
    let metadata_size =
        metadata_pages.checked_mul(PAGE_SIZE_USIZE)?;

    let metadata_size_u64 =
        u64::try_from(metadata_size).ok()?;

    let metadata_end =
        metadata_start.checked_add(metadata_size_u64)?;

    let metadata_base =
        usize::try_from(metadata_start).ok()?;

    let metadata_end_usize =
        metadata_base.checked_add(metadata_size)?;

    let metadata_pointer = metadata_base as *mut u8;

    // 管理領域をゼロ初期化する。
    unsafe {
        core::ptr::write_bytes(
            metadata_pointer,
            0,
            metadata_size,
        );
    }

    // 領域情報配列を管理領域の先頭に置く。
    let regions_pointer =
        metadata_pointer.cast::<RegionInfo>();

    let region_table_bytes =
        size_of::<RegionInfo>().checked_mul(region_count)?;

    let mut bitmap_cursor = align_up(
        metadata_base.checked_add(region_table_bytes)?,
        align_of::<u64>(),
    )?;

    let mut current_region = 0usize;

    // 各Conventional Memory領域の情報を構築する。
    for descriptor_index in 0..descriptor_count {
        let descriptor = super::uefi::read_descriptor(
            map_base,
            descriptor_size,
            descriptor_index,
        )?;

        if descriptor.memory_type
            != super::uefi::EFI_CONVENTIONAL_MEMORY
        {
            continue;
        }

        let page_count =
            usize::try_from(descriptor.number_of_pages).ok()?;

        let bytes = bitmap::byte_size(page_count)?;

        let used_bitmap = bitmap_cursor;
        bitmap_cursor = bitmap_cursor.checked_add(bytes)?;

        let start_bitmap = bitmap_cursor;
        bitmap_cursor = bitmap_cursor.checked_add(bytes)?;

        let end_bitmap = bitmap_cursor;
        bitmap_cursor = bitmap_cursor.checked_add(bytes)?;

        if bitmap_cursor > metadata_end_usize {
            return None;
        }

        let region = RegionInfo {
            physical_start: descriptor.physical_start,
            page_count,
            bitmap_bytes: bytes,
            used_bitmap,
            start_bitmap,
            end_bitmap,
        };

        unsafe {
            regions_pointer
                .add(current_region)
                .write(region);
        }

        current_region = current_region.checked_add(1)?;
    }

    if current_region != region_count {
        return None;
    }

    // 物理アドレス0のページを予約する。
    for index in 0..region_count {
        let region = unsafe {
            regions_pointer.add(index).read()
        };

        if region.physical_start == 0 {
            let used = unsafe {
                core::slice::from_raw_parts_mut(
                    region.used_bitmap as *mut u8,
                    region.bitmap_bytes,
                )
            };

            bitmap::set(
                used,
                region.page_count,
                0,
            )?;
        }
    }

    // ビットマップとRegionInfo自身が置かれたページを予約する。
    let mut metadata_reserved = false;

    for index in 0..region_count {
        let region = unsafe {
            regions_pointer.add(index).read()
        };

        let region_size = (region.page_count as u64)
            .checked_mul(PAGE_SIZE)?;

        let region_end =
            region.physical_start.checked_add(region_size)?;

        if metadata_start < region.physical_start
            || metadata_end > region_end
        {
            continue;
        }

        let offset =
            metadata_start.checked_sub(region.physical_start)?;

        if offset % PAGE_SIZE != 0 {
            return None;
        }

        let start_page =
            usize::try_from(offset / PAGE_SIZE).ok()?;

        let used = unsafe {
            core::slice::from_raw_parts_mut(
                region.used_bitmap as *mut u8,
                region.bitmap_bytes,
            )
        };

        bitmap::set_range(
            used,
            region.page_count,
            start_page,
            metadata_pages,
        )?;

        metadata_reserved = true;
        break;
    }

    if !metadata_reserved {
        return None;
    }

    Some(AllocatorState {
        regions: metadata_base,
        region_count,
        initialized: true,
    })
}

/// UEFI Memory Mapを検証し、物理メモリアロケータを初期化する。
pub fn init(info: &crate::BootInfo) -> bool {
    let _guard = acquire_allocator_lock();

    if read_allocator_state().initialized {
        return false;
    }

    if !super::uefi::init(info) {
        return false;
    }

    let map_state = super::uefi::state();

    if !map_state.initialized
        || map_state.descriptor_count == 0
    {
        return false;
    }

    // 必要な管理領域サイズを計算する。
    let (region_count, metadata_pages) =
        match calculate_metadata_layout(
            map_state.base,
            map_state.descriptor_size,
            map_state.descriptor_count,
        ) {
            Some(value) => value,
            None => return false,
        };

    // Conventional Memory内から管理領域を探す。
    let metadata_start = match find_metadata_start(
        map_state.base,
        map_state.descriptor_size,
        map_state.descriptor_count,
        metadata_pages,
    ) {
        Some(address) => address,
        None => return false,
    };

    // 管理情報とビットマップを構築する。
    let state = match build_regions(
        map_state.base,
        map_state.descriptor_size,
        map_state.descriptor_count,
        region_count,
        metadata_start,
        metadata_pages,
    ) {
        Some(value) => value,
        None => return false,
    };

    unsafe {
        core::ptr::write_volatile(
            core::ptr::addr_of_mut!(ALLOCATOR_STATE),
            state,
        );
    }

    true
}

/// 現在の物理メモリ使用状況を取得する。
pub fn statistics() -> Option<MemoryStats> {
    let _guard = acquire_allocator_lock();

    let state = read_allocator_state();

    if !state.initialized {
        return None;
    }

    let regions =
        state.regions as *const RegionInfo;

    let mut total_pages = 0u64;
    let mut allocated_pages = 0u64;

    for index in 0..state.region_count {
        let region = unsafe {
            regions.add(index).read()
        };

        let used = unsafe {
            core::slice::from_raw_parts(
                region.used_bitmap as *const u8,
                region.bitmap_bytes,
            )
        };

        let allocated = bitmap::count_set(
            used,
            region.page_count,
        )?;

        total_pages = total_pages.checked_add(
            u64::try_from(region.page_count).ok()?,
        )?;

        allocated_pages = allocated_pages.checked_add(
            u64::try_from(allocated).ok()?,
        )?;
    }

    if allocated_pages > total_pages {
        return None;
    }

    let free_pages = total_pages - allocated_pages;

    let total_bytes = total_pages.checked_mul(PAGE_SIZE)?;
    let allocated_bytes =
        allocated_pages.checked_mul(PAGE_SIZE)?;
    let free_bytes = free_pages.checked_mul(PAGE_SIZE)?;

    Some(MemoryStats {
        conventional_regions: state.region_count as u64,
        total_pages,
        allocated_pages,
        free_pages,
        total_bytes,
        allocated_bytes,
        free_bytes,
    })
}

/// 物理ページを1つ確保する。
pub fn allocate_page() -> Option<u64> {
    allocate_pages(1)
}

/// 連続した物理ページを確保する。
///
/// 戻り値は確保した領域の先頭物理アドレス。
/// 確保した領域はゼロ初期化される。
pub fn allocate_pages(page_count: usize) -> Option<u64> {
    if page_count == 0 {
        return None;
    }

    let allocation_bytes =
        page_count.checked_mul(PAGE_SIZE_USIZE)?;

    let _guard = acquire_allocator_lock();

    let state = read_allocator_state();

    if !state.initialized {
        return None;
    }

    let regions =
        state.regions as *const RegionInfo;

    for index in 0..state.region_count {
        let region = unsafe {
            regions.add(index).read()
        };

        if page_count > region.page_count {
            continue;
        }

        let used = unsafe {
            core::slice::from_raw_parts(
                region.used_bitmap as *const u8,
                region.bitmap_bytes,
            )
        };

        // 使用中ビットが0の連続領域を探す。
        let start_page = match bitmap::find_free_run(
            used,
            region.page_count,
            page_count,
            0,
        ) {
            Some(value) => value,
            None => continue,
        };

        let end_page = start_page.checked_add(
            page_count.checked_sub(1)?,
        )?;

        let byte_offset = (start_page as u64)
            .checked_mul(PAGE_SIZE)?;

        let address = region.physical_start
            .checked_add(byte_offset)?;

        let pointer =
            usize::try_from(address).ok()? as *mut u8;

        // Start / End / Used を更新する。
        let starts = unsafe {
            core::slice::from_raw_parts_mut(
                region.start_bitmap as *mut u8,
                region.bitmap_bytes,
            )
        };

        if bitmap::set(
            starts,
            region.page_count,
            start_page,
        ).is_none() {
            return None;
        }

        let ends = unsafe {
            core::slice::from_raw_parts_mut(
                region.end_bitmap as *mut u8,
                region.bitmap_bytes,
            )
        };

        if bitmap::set(
            ends,
            region.page_count,
            end_page,
        ).is_none() {
            let _ = bitmap::clear(
                starts,
                region.page_count,
                start_page,
            );

            return None;
        }

        let used = unsafe {
            core::slice::from_raw_parts_mut(
                region.used_bitmap as *mut u8,
                region.bitmap_bytes,
            )
        };

        if bitmap::set_range(
            used,
            region.page_count,
            start_page,
            page_count,
        ).is_none() {
            let _ = bitmap::clear(
                starts,
                region.page_count,
                start_page,
            );

            let _ = bitmap::clear(
                ends,
                region.page_count,
                end_page,
            );

            return None;
        }

        // 確保状態を登録できたのでロックを解放する。
        drop(_guard);

        // 確保したページをゼロ初期化する。
        unsafe {
            core::ptr::write_bytes(
                pointer,
                0,
                allocation_bytes,
            );
        }

        return Some(address);
    }

    None
}

/// 物理ページを1つ解放する。
pub fn free_page(address: u64) -> bool {
    free_pages(address, 1)
}

/// 確保済みの連続した物理ページを解放する。
///
/// 確保時と同じ開始アドレス・ページ数が必要。
/// 部分解放・未確保領域の解放・二重解放は失敗する。
pub fn free_pages(
    address: u64,
    page_count: usize,
) -> bool {
    if address == 0
        || address % PAGE_SIZE != 0
        || page_count == 0
    {
        return false;
    }

    let page_count_u64 = match u64::try_from(page_count) {
        Ok(value) => value,
        Err(_) => return false,
    };

    let allocation_size =
        match page_count_u64.checked_mul(PAGE_SIZE) {
            Some(value) => value,
            None => return false,
        };

    if address.checked_add(allocation_size).is_none() {
        return false;
    }

    let _guard = acquire_allocator_lock();

    let state = read_allocator_state();

    if !state.initialized {
        return false;
    }

    let regions =
        state.regions as *const RegionInfo;

    // 解放対象が属している領域を探す。
    let mut selected_region = None;
    let mut start_page = 0usize;

    for index in 0..state.region_count {
        let region = unsafe {
            regions.add(index).read()
        };

        let region_size = match
        (region.page_count as u64).checked_mul(PAGE_SIZE)
        {
            Some(value) => value,
            None => return false,
        };

        let region_end = match
        region.physical_start.checked_add(region_size)
        {
            Some(value) => value,
            None => return false,
        };

        if address < region.physical_start
            || address >= region_end
        {
            continue;
        }

        let offset = address - region.physical_start;

        if offset % PAGE_SIZE != 0 {
            return false;
        }

        let page_index =
            match usize::try_from(offset / PAGE_SIZE) {
                Ok(value) => value,
                Err(_) => return false,
            };

        let end_exclusive =
            match page_index.checked_add(page_count) {
                Some(value) => value,
                None => return false,
            };

        if end_exclusive > region.page_count {
            return false;
        }

        selected_region = Some(region);
        start_page = page_index;
        break;
    }

    let region = match selected_region {
        Some(value) => value,
        None => return false,
    };

    let end_page = match
    start_page.checked_add(page_count - 1)
    {
        Some(value) => value,
        None => return false,
    };

    let used = unsafe {
        core::slice::from_raw_parts(
            region.used_bitmap as *const u8,
            region.bitmap_bytes,
        )
    };

    let starts = unsafe {
        core::slice::from_raw_parts(
            region.start_bitmap as *const u8,
            region.bitmap_bytes,
        )
    };

    let ends = unsafe {
        core::slice::from_raw_parts(
            region.end_bitmap as *const u8,
            region.bitmap_bytes,
        )
    };

    // 対象範囲がすべて使用中か確認する。
    if bitmap::range_is_set(
        used,
        region.page_count,
        start_page,
        page_count,
    ) != Some(true) {
        return false;
    }

    // 確保開始位置と終了位置が一致するか確認する。
    if bitmap::get(
        starts,
        region.page_count,
        start_page,
    ) != Some(true) {
        return false;
    }

    if bitmap::get(
        ends,
        region.page_count,
        end_page,
    ) != Some(true) {
        return false;
    }

    if page_count > 1 {
        let interior_length = page_count - 1;

        // 要求範囲の途中に別のEndがないこと。
        if bitmap::range_is_clear(
            ends,
            region.page_count,
            start_page,
            interior_length,
        ) != Some(true) {
            return false;
        }

        // 要求範囲の途中に別のStartがないこと。
        if bitmap::range_is_clear(
            starts,
            region.page_count,
            start_page + 1,
            interior_length,
        ) != Some(true) {
            return false;
        }
    }

    // 確保記録を解除する。
    let starts = unsafe {
        core::slice::from_raw_parts_mut(
            region.start_bitmap as *mut u8,
            region.bitmap_bytes,
        )
    };

    let ends = unsafe {
        core::slice::from_raw_parts_mut(
            region.end_bitmap as *mut u8,
            region.bitmap_bytes,
        )
    };

    let used = unsafe {
        core::slice::from_raw_parts_mut(
            region.used_bitmap as *mut u8,
            region.bitmap_bytes,
        )
    };

    if bitmap::clear(
        starts,
        region.page_count,
        start_page,
    ).is_none() {
        return false;
    }

    if bitmap::clear(
        ends,
        region.page_count,
        end_page,
    ).is_none() {
        return false;
    }

    if bitmap::clear_range(
        used,
        region.page_count,
        start_page,
        page_count,
    ).is_none() {
        return false;
    }

    true
}
