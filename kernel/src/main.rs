//TekitouOS/kernel/src/main.rs
#![no_std]
#![no_main]
extern crate alloc;

mod memory;
mod paging;
mod self_test;
mod heap;
mod cpu;
mod basic_renderer;
pub mod serial;
mod gdt;
mod idt;
mod pic;
mod font;
mod console;
mod keyboard;
mod input;
mod shell;
mod acpi;

use crate::basic_renderer::{ScreenColor, fill_screen};
use core::cell::UnsafeCell;
use core::mem::{MaybeUninit, size_of};
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

#[macro_export]
macro_rules! fatal {
    ($($arg:tt)*) => {{
        $crate::println!("[FATAL] {}", core::format_args!($($arg)*));
        $crate::halt()
    }};
}

#[macro_export]
macro_rules! print {
    ($($arg:tt)*) => {{
        $crate::console::_print(
            core::format_args!($($arg)*)
        );
    }};
}

#[macro_export]
macro_rules! println {
    () => {
        $crate::print!("\n")
    };

    ($($arg:tt)*) => {{
        $crate::print!(
            "{}\n",
            core::format_args!($($arg)*)
        );
    }};
}

const BOOT_INFO_MAGIC: u64 = 0x5445_4B49_544F_4F53;
const BOOT_INFO_VERSION: u32 = 3;

const PIXEL_BLT_ONLY: u32 = 3;

/// UEFI の EFI_MEMORY_DESCRIPTOR の最小サイズ。
const MIN_DESCRIPTOR_SIZE: u64 = 40;
const EXPECTED_DESCRIPTOR_VERSION: u32 = 1;

/// メモリマップのコピー先サイズ。足りなければ増やす。
const MAX_MEMORY_MAP_SIZE: usize = 128 * 1024;

static BOOT_INFO_PTR: AtomicPtr<BootInfo> =
    AtomicPtr::new(core::ptr::null_mut());

static HALTING: AtomicBool = AtomicBool::new(false);

#[repr(C)]
#[derive(Clone, Copy)]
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

    pub memory_map: u64,
    pub memory_map_size: u64,
    pub memory_map_descriptor_size: u64,
    pub memory_map_descriptor_version: u32,

    pub acpi_rsdp: u64,
}

// ---- 自前の保存領域(.bss) ----

struct BootStorage<T>(UnsafeCell<T>);
// 単一コア・初期化時の1回しか書かないので Sync を手動で付ける。
unsafe impl<T> Sync for BootStorage<T> {}

#[repr(C, align(16))]
struct MapBuffer([u8; MAX_MEMORY_MAP_SIZE]);

static BOOT_INFO_STORAGE: BootStorage<MaybeUninit<BootInfo>> =
    BootStorage(UnsafeCell::new(MaybeUninit::uninit()));

static MEMORY_MAP_STORAGE: BootStorage<MapBuffer> =
    BootStorage(UnsafeCell::new(MapBuffer([0; MAX_MEMORY_MAP_SIZE])));

// ---- エントリポイント ----

#[unsafe(no_mangle)]
pub extern "win64" fn _start(boot_info: *const BootInfo) -> !{

    unsafe {
        core::arch::asm!("cli", options(nomem, nostack));
    }

    serial::init();

    println!("Successfully moved to TekitouOS Kernel.");

    println!("Checking BootInfo ...");

    // 検証 → 自前領域へコピー → コピー側への参照を得る。
    let info = init_boot_info(boot_info);

    println!("Checked BootInfo!");

    if let Err(error) = console::init(info) {
        println!(
        "[FATAL] Console initialization failed: {:?}",
        error
    );

        halt();
    }

    println!("====================");
    println!("TekitouOS");
    println!("(C) 2023-2026 1510ty");
    println!("====================");
    println!("Starting TekitouOS ...");
    println!("TekitouOSを起動しています...");

    println!("GDTの初期化中...");

    gdt::init();

    println!("GDTの初期化完了!");
    println!("IDTの初期化中...");


    idt::init();

    println!("IDTの初期化完了!");

    println!("ACPIの初期化中...");

    match acpi::init(info.acpi_rsdp) {
        Ok(()) => {
            println!("ACPIの初期化完了!");
            match acpi::is_acpi_mode_enabled() {
                Ok(true) => {
                    println!("[ACPI] SCI_EN: Enabled");
                }

                Ok(false) => {
                    println!("[ACPI] SCI_EN: Disabled");
                }

                Err(error) => {
                    println!(
            "[ACPI] SCI_EN check failed: {:?}",
            error
        );
                }
            }
        }

        Err(error) => {
            println!(
            "[注意] ACPIの初期化に失敗しました: {:?}",
            error
        );
        }
    }





    println!("PICの初期化中...");


    pic::init_and_mask_all();

    pic::pit_init(100);
    pic::unmask(0);

    println!("PICの初期化完了!");

    println!("PS/2キーボードを初期化中...");

    match keyboard::init() {
        Ok(()) => {
            println!("PS/2キーボードの初期化完了!");
        }

        Err(error) => {
            println!(
            "[注意] PS/2キーボードの初期化に失敗しました: {:?}",
            error
        );
        }
    }



    println!("メモリ関連の初期化中...");

    if !memory::init(info) {
        halt();
    }

    println!("メモリ関連の初期化成功!");
    println!("NXEの初期化中...");

    if cpu::enable_nxe().is_err() {
        halt();
    }

    println!("NXEの初期化成功!");
    println!("PML4の切り替え中...");

    // _start は戻らないので、この変数は drop されない。
    // (名前に _ を付けても、単独の `_` と違って即 drop はされない)
    let _kernel_space = crate::paging::change_pml4::change_pml4();

    println!("PML4の切り替え成功!");
    println!("ヒープの初期化中...");


    if !heap::init() {
        halt();
    }

    println!("ヒープの初期化成功!");

    println!("セルフテストの実行中...");

    self_test::run();

    println!("セルフテスト合格!");

    println!("TekitouOSの起動に成功しました: ??秒");

    let mut keyboard_state = keyboard::Keyboard::new();
    let mut line_editor = input::LineEditor::new();

    print!("tekitou@kernel:~$ ");

    unsafe { core::arch::asm!("sti", options(nomem, nostack)); }
    //
    // let mut last = 0;
    loop {
        unsafe { core::arch::asm!("hlt", options(nomem, nostack)); }
        while let Some(event) = keyboard_state.pop_event() {
            match line_editor.process(event) {
                input::LineStatus::Editing => {}

                input::LineStatus::Submitted => {
                    let result = shell::execute(
                        line_editor.as_str()
                    );

                    line_editor.clear();

                    match result {
                        shell::CommandResult::Continue => {}

                        shell::CommandResult::PowerOffRequested => {
                            println!("ACPI S5へ移行中...");
                            match acpi::poweroff() {
                                Ok(()) => unreachable!(),
                                Err(error) => {
                                    println!("電源OFFに失敗しました: {:?}", error);
                                }
                            }
                        }
                    }

                    print!("tekitou@kernel:~$ ");
                }
            }
        }

        // let t = idt::TICKS.load(Ordering::Relaxed);
        // if t / 100 != last {
        //     last = t / 100;
        //     println!("tick {}s", last);
        // }
    }
}

// ---- BootInfo ----

fn init_boot_info(boot_info: *const BootInfo) -> &'static BootInfo {
    if boot_info.is_null() || !boot_info.is_aligned() {
        halt();
    }

    // 先頭16バイトだけ生ポインターで読む
    let (magic, version, struct_size) = unsafe {
        (
            (&raw const (*boot_info).magic).read_volatile(),
            (&raw const (*boot_info).version).read_volatile(),
            (&raw const (*boot_info).struct_size).read_volatile(),
        )
    };

    if magic != BOOT_INFO_MAGIC
        || version != BOOT_INFO_VERSION
        || struct_size as usize != size_of::<BootInfo>()
    {
        halt();
    }

    // サイズが一致したので全体をコピーする
    let mut copy: BootInfo = unsafe { core::ptr::read(boot_info) };

    if !framebuffer_is_valid(&copy) || !memory_map_is_valid(&copy) {
        halt();
    }

    // メモリマップ本体も自前領域へコピーし、コピー側を指すよう書き換える。
    let dst = MEMORY_MAP_STORAGE.0.get() as *mut u8;
    unsafe {
        core::ptr::copy(
            copy.memory_map as *const u8,
            dst,
            copy.memory_map_size as usize,
        );
    }
    copy.memory_map = dst as u64;

    // BootInfo もコピー側を使う。
    let info: &'static BootInfo = unsafe {
        (*BOOT_INFO_STORAGE.0.get()).write(copy)
    };

    BOOT_INFO_PTR.store(
        core::ptr::from_ref(info).cast_mut(),
        Ordering::Release,
    );

    info
}

fn framebuffer_is_valid(info: &BootInfo) -> bool {

    const PIXEL_RGB: u32 = 0;
    const PIXEL_BGR: u32 = 1;

    if !matches!(info.pixel_format, PIXEL_RGB | PIXEL_BGR) { return false; }


    if info.framebuffer_base == 0
        || info.framebuffer_size == 0
        || info.framebuffer_width == 0
        || info.framebuffer_height == 0
        || info.pixels_per_scan_line < info.framebuffer_width
    {
        return false;
    }

    // 1ピクセル4バイトとして、必要サイズ以上あるか。
    let required = (info.pixels_per_scan_line as u64)
        .checked_mul(info.framebuffer_height as u64)
        .and_then(|v| v.checked_mul(4));

    match required {
        Some(bytes) => {
            info.framebuffer_size >= bytes
                && info.framebuffer_base
                .checked_add(info.framebuffer_size)
                .is_some()
        }
        None => false,
    }
}

fn memory_map_is_valid(info: &BootInfo) -> bool {
    info.memory_map != 0
        && info.memory_map_size != 0
        && info.memory_map_size <= MAX_MEMORY_MAP_SIZE as u64
        && info.memory_map_descriptor_size >= MIN_DESCRIPTOR_SIZE
        && info.memory_map_size % info.memory_map_descriptor_size == 0
        && info.memory_map_descriptor_version == EXPECTED_DESCRIPTOR_VERSION
        && info.memory_map.checked_add(info.memory_map_size).is_some()
}

// ---- ページング ----

// ---- 停止 / panic ----

#[track_caller]
fn halt() -> ! {
    if !HALTING.swap(true, Ordering::SeqCst) {
        let loc = core::panic::Location::caller();
        println!("TekitouOS halted at {}:{}:{}", loc.file(), loc.line(), loc.column());

        let info = BOOT_INFO_PTR.load(Ordering::Acquire);
        if !info.is_null() {
            unsafe {
                fill_screen(&*info, ScreenColor::Blue);
            }
        }
    }

    halt_forever()
}

fn halt_forever() -> ! {
    unsafe { core::arch::asm!("cli", options(nomem, nostack)); }
    loop {
        core::hint::spin_loop();
    }
}

static PANICKING: AtomicBool = AtomicBool::new(false);

#[panic_handler]
fn panic(info: &PanicInfo<'_>) -> ! {
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack));
    }

    if PANICKING.swap(true, Ordering::SeqCst) {
        halt_forever();
    }

    println!("[PANIC] {}", info);
    halt();
}