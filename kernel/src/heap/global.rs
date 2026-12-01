
use core::alloc::{GlobalAlloc, Layout};
use core::cell::UnsafeCell;
use core::hint::spin_loop;
use core::ptr;
use core::sync::atomic::{AtomicBool, Ordering};

use super::free_list::{self, FreeBlock};
use super::mapping;

/// ヒープ全体を管理するアロケータ。
pub struct HeapAllocator {
    lock: AtomicBool,
    initialized: AtomicBool,

    free_head: UnsafeCell<*mut FreeBlock>,
    next_virtual: UnsafeCell<u64>,
}

// ロックによって内部データへの同時アクセスを防止する。
unsafe impl Sync for HeapAllocator {}

struct AllocationGuard<'a> {
    lock: &'a AtomicBool,
}

impl Drop for AllocationGuard<'_> {
    fn drop(&mut self) {
        self.lock.store(false, Ordering::Release);
    }
}

impl HeapAllocator {
    /// 新しいアロケータを作成する。
    const fn new() -> Self {
        Self {
            lock: AtomicBool::new(false),
            initialized: AtomicBool::new(false),
            free_head: UnsafeCell::new(ptr::null_mut()),
            next_virtual: UnsafeCell::new(0),
        }
    }

    /// ヒープロックを取得する。
    fn acquire_lock(&self) -> AllocationGuard<'_> {
        while self.lock.compare_exchange_weak(
            false,
            true,
            Ordering::Acquire,
            Ordering::Relaxed,
        ).is_err() {
            spin_loop();
        }

        AllocationGuard {
            lock: &self.lock,
        }
    }
}

/// カーネル全体で使用するグローバルアロケータ。
#[global_allocator]
static GLOBAL_ALLOCATOR: HeapAllocator = HeapAllocator::new();

/// ヒープを初期化する。
///
/// mapping::initialize()でアンカーページを確保し、
/// 最初のヒープ拡張位置を登録する。
pub fn init() -> bool {
    let _guard = GLOBAL_ALLOCATOR.acquire_lock();



    if GLOBAL_ALLOCATOR.initialized.load(Ordering::Relaxed) {
        return false;
    }


    //↓こいつでエラー
    let next_virtual = match mapping::initialize() {
        Some(address) => address,
        None => return false,
    };


    unsafe {
        *GLOBAL_ALLOCATOR.free_head.get() = ptr::null_mut();
        *GLOBAL_ALLOCATOR.next_virtual.get() = next_virtual;
    }

    GLOBAL_ALLOCATOR
        .initialized
        .store(true, Ordering::Release);

    true
}

unsafe impl GlobalAlloc for HeapAllocator {
    /// メモリを確保する。
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // ゼロサイズの割り当て。
        if layout.size() == 0 {
            return layout.align() as *mut u8;
        }

        if !self.initialized.load(Ordering::Acquire) {
            return ptr::null_mut();
        }

        let _guard = self.acquire_lock();

        if !self.initialized.load(Ordering::Relaxed) {
            return ptr::null_mut();
        }

        let free_head = unsafe {
            &mut *self.free_head.get()
        };

        // 既存の空き領域からFirst Fitで確保する。
        let pointer = unsafe {
            free_list::allocate(free_head, layout)
        };

        if !pointer.is_null() {
            return pointer;
        }

        // ヘッダー・アラインメント・余白を含めて
        // 必要なヒープ拡張サイズを計算する。
        let required_bytes = match layout.size()
            .checked_add(layout.align())
            .and_then(|value| value.checked_add(64))
        {
            Some(value) => value,
            None => return ptr::null_mut(),
        };

        let next_virtual = unsafe {
            &mut *self.next_virtual.get()
        };

        // ヒープを拡張する。
        let (virtual_start, allocation_bytes) =
            match mapping::grow(
                next_virtual,
                required_bytes,
            ) {
                Some(value) => value,
                None => return ptr::null_mut(),
            };

        // 新しくマッピングした領域をFree Listに追加する。
        if !unsafe {
            free_list::insert_free_block(
                free_head,
                virtual_start,
                allocation_bytes,
            )
        } {
            return ptr::null_mut();
        }

        // 追加した領域から改めて確保する。
        unsafe {
            free_list::allocate(free_head, layout)
        }
    }

    /// メモリを解放する。
    unsafe fn dealloc(
        &self,
        pointer: *mut u8,
        layout: Layout,
    ) {
        if pointer.is_null() || layout.size() == 0 {
            return;
        }

        if !self.initialized.load(Ordering::Acquire) {
            return;
        }

        let _guard = self.acquire_lock();

        let free_head = unsafe {
            &mut *self.free_head.get()
        };

        let _ = unsafe {
            free_list::deallocate(
                free_head,
                pointer,
                layout,
            )
        };
    }
}
