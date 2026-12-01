#![no_std]
#![no_main]
extern crate alloc;

mod memory;
mod paging;
mod self_test;
mod heap;
mod cpu;
mod basic_renderer;

use core::mem::size_of;
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicPtr, Ordering};
use crate::basic_renderer::{fill_screen, ScreenColor};

const BOOT_INFO_MAGIC: u64 = 0x5445_4B49_544F_4F53;
const BOOT_INFO_VERSION: u32 = 2;

static BOOT_INFO_PTR: AtomicPtr<BootInfo> =
    AtomicPtr::new(core::ptr::null_mut());

#[repr(C)]
pub struct BootInfo {
    pub magic: u64,
    pub version: u32,
    pub struct_size: u32,

    pub kernel_load_base: u64,
    pub kernel_size: u64,

    pub framebuffer_base: u64,
    pub framebuffer_size: u64,
    pub framebuffer_width: u32,
    pub framebuffer_height: u32,
    pub pixels_per_scan_line: u32,
    pub pixel_format: u32,
    pub pixel_information: [u32; 4],

    // ExitBootServices 後もカーネルが利用するメモリマップ情報
    pub memory_map: u64,
    pub memory_map_size: u64,
    pub memory_map_descriptor_size: u64,
    pub memory_map_descriptor_version: u32,
}

#[unsafe(no_mangle)]
pub extern "win64" fn _start(
    boot_info: *const BootInfo,
) -> ! {

    // BootInfoを検証し、グローバルに登録する。
    check_boot_info(boot_info);

    // 検証済みのBootInfoを参照する。
    let info = unsafe {
        &*boot_info
    };

    fill_screen(info, ScreenColor::White);


    if !memory::init(info) {
        halt();
    }

    if cpu::enable_nxe().is_err() {
        halt();
    }

    change_pml4();

    if !heap::init() {
        halt();
    }

    self_test::run();

    fill_screen(info, ScreenColor::Green) ;

    loop {
        core::hint::spin_loop();
    }
}

fn check_boot_info(boot_info: *const BootInfo) {
    // BootInfo ポインターの検証
    if boot_info.is_null() {
        halt();
    }

    // null でないことを確認してから参照する
    let info = unsafe { &*boot_info };

    // BootInfo の形式とバージョンを検証
    if info.magic != BOOT_INFO_MAGIC
        || info.version != BOOT_INFO_VERSION
        || info.struct_size as usize != size_of::<BootInfo>()
    {
        halt();
    }

    // フレームバッファ情報を検証
    if info.framebuffer_base == 0
        || info.framebuffer_size == 0
        || info.framebuffer_width == 0
        || info.framebuffer_height == 0
        || info.pixels_per_scan_line < info.framebuffer_width
        || info.pixel_format == 3
    {
        halt();
    }

    BOOT_INFO_PTR.store(
        boot_info as *mut BootInfo,
        Ordering::Release,
    );

    // メモリマップ情報を検証
    if info.memory_map == 0
        || info.memory_map_size == 0
        || info.memory_map_descriptor_size == 0
        || info.memory_map_size % info.memory_map_descriptor_size != 0
    {
        halt();
    }
}


fn change_pml4() {
    // 独自のカーネルアドレス空間を作成する。
    let mut kernel_address_space =
        match paging::AddressSpace::new() {
            Some(space) => space,
            None => halt(),
        };

    // UEFIから引き継いだマッピングを継承する。
    if !unsafe {
        kernel_address_space.inherit_current_mappings()
    } {
        halt();
    }

    // 新しいPML4に切り替える。
    let _previous_cr3 = match unsafe {
        kernel_address_space.activate()
    } {
        Some(cr3) => cr3,
        None => halt(),
    };

}


fn halt() -> ! {
    // BootInfoを取得する。
    let info = BOOT_INFO_PTR.load(Ordering::Acquire);

    // 有効なBootInfoがあれば画面を青くする。
    if !info.is_null() {
        unsafe {
            let _ = fill_screen(
                &*info,
                ScreenColor::Blue,
            );
        }
    }

    // CPUを停止する。
    loop {
        core::hint::spin_loop();
    }
}

#[panic_handler]
fn panic(_info: &PanicInfo<'_>) -> ! {
    halt();
}