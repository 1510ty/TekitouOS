
use alloc::alloc::{alloc, alloc_zeroed, dealloc, realloc};
use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use core::alloc::Layout;
use core::ptr::{read_volatile, write_bytes};
use core::sync::atomic::{AtomicUsize, Ordering};

// --------------------------------------------------
// String
// --------------------------------------------------

fn test_string() {
    const REPEATS: usize = 16_384;
    const TEXT: &[u8] = b"TekitouOS";

    let mut string = String::new();

    for _ in 0..REPEATS {
        string.push_str("TekitouOS");
    }

    assert!(string.len() == REPEATS * TEXT.len());

    // 全データを検証する。
    for (index, byte) in string.as_bytes().iter().enumerate() {
        assert!(*byte == TEXT[index % TEXT.len()]);
    }

    // 容量の縮小も試す。
    string.shrink_to_fit();

    assert!(string.len() == REPEATS * TEXT.len());

    for (index, byte) in string.as_bytes().iter().enumerate() {
        assert!(*byte == TEXT[index % TEXT.len()]);
    }

    drop(string);
}

// --------------------------------------------------
// Vec
// --------------------------------------------------

fn vector_value(index: u64) -> u64 {
    index.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ 0xA5A5_5A5A_DEAD_BEEF
}

fn test_vec() {
    const COUNT: usize = 131_072;

    let mut values = Vec::new();

    // 容量を指定せず、何度も再確保させる。
    for index in 0..COUNT as u64 {
        values.push(vector_value(index));
    }

    assert!(values.len() == COUNT);

    for index in 0..COUNT {
        assert!(values[index] == vector_value(index as u64));
    }

    // 要素の移動も検証する。
    values.reverse();

    for index in 0..COUNT {
        let expected = vector_value((COUNT - 1 - index) as u64);
        assert!(values[index] == expected);
    }

    values.reverse();

    values.shrink_to_fit();

    for index in 0..COUNT {
        assert!(values[index] == vector_value(index as u64));
    }

    drop(values);
}

// --------------------------------------------------
// Box / Drop
// --------------------------------------------------

static DROP_COUNT: AtomicUsize = AtomicUsize::new(0);

struct DropProbe {
    value: usize,
}

impl Drop for DropProbe {
    fn drop(&mut self) {
        // 値が有効であることも確認する。
        assert!(self.value < 4096);

        DROP_COUNT.fetch_add(1, Ordering::Relaxed);
    }
}

fn test_box() {
    const COUNT: usize = 4096;

    DROP_COUNT.store(0, Ordering::Relaxed);

    let mut objects: Vec<Box<DropProbe>> =
        Vec::with_capacity(COUNT);

    for index in 0..COUNT {
        objects.push(Box::new(DropProbe {
            value: index,
        }));
    }

    assert!(objects.len() == COUNT);

    for (index, object) in objects.iter().enumerate() {
        assert!(object.value == index);
    }

    // 4096個すべてのDropを実行する。
    drop(objects);

    assert!(
        DROP_COUNT.load(Ordering::Relaxed) == COUNT
    );
}

// --------------------------------------------------
// Zero Sized Types
// --------------------------------------------------

fn test_zero_sized_types() {
    let object = Box::new(());
    drop(object);

    let mut values: Vec<()> = Vec::new();

    for _ in 0..100_000 {
        values.push(());
    }

    assert!(values.len() == 100_000);

    drop(values);
}

// --------------------------------------------------
// Raw allocation helpers
// --------------------------------------------------

unsafe fn verify_bytes(
    pointer: *mut u8,
    size: usize,
    expected: u8,
) {
    for index in 0..size {
        let actual = unsafe {
            read_volatile(pointer.add(index))
        };

        assert!(actual == expected);
    }
}

// --------------------------------------------------
// Alignment
// --------------------------------------------------

fn test_alignment() {
    const ALIGNMENTS: [usize; 15] = [
        1,
        2,
        4,
        8,
        16,
        32,
        64,
        128,
        256,
        512,
        1024,
        2048,
        4096,
        8192,
        16384,
    ];

    for (index, alignment) in ALIGNMENTS.iter().copied().enumerate() {
        let size = 97 + index * 13;

        let layout = Layout::from_size_align(
            size,
            alignment,
        )
            .unwrap();

        let pointer = unsafe {
            alloc(layout)
        };

        assert!(!pointer.is_null());

        assert!(
            pointer as usize % alignment == 0
        );

        let pattern = 0x31u8.wrapping_add(index as u8);

        unsafe {
            write_bytes(pointer, pattern, size);
            verify_bytes(pointer, size, pattern);
            dealloc(pointer, layout);
        }
    }
}

// --------------------------------------------------
// Zeroed allocation / Realloc
// --------------------------------------------------

fn test_zeroed() {
    let layout = Layout::from_size_align(
        16 * 1024,
        256,
    )
        .unwrap();

    let pointer = unsafe {
        alloc_zeroed(layout)
    };

    assert!(!pointer.is_null());

    unsafe {
        verify_bytes(
            pointer,
            layout.size(),
            0,
        );

        dealloc(pointer, layout);
    }
}

fn test_realloc() {
    let old_layout = Layout::from_size_align(
        257,
        64,
    )
        .unwrap();

    let old_pointer = unsafe {
        alloc(old_layout)
    };

    assert!(!old_pointer.is_null());

    unsafe {
        write_bytes(
            old_pointer,
            0xA7,
            old_layout.size(),
        );
    }

    const NEW_SIZE: usize = 16 * 1024 + 37;

    let new_pointer = unsafe {
        realloc(
            old_pointer,
            old_layout,
            NEW_SIZE,
        )
    };

    assert!(!new_pointer.is_null());

    assert!(
        new_pointer as usize % old_layout.align() == 0
    );

    // 元の257バイトが保持されていることを検証。
    unsafe {
        verify_bytes(
            new_pointer,
            old_layout.size(),
            0xA7,
        );
    }

    let new_layout = Layout::from_size_align(
        NEW_SIZE,
        old_layout.align(),
    )
        .unwrap();

    unsafe {
        dealloc(new_pointer, new_layout);
    }
}

// --------------------------------------------------
// Free Block Coalescing
// --------------------------------------------------

fn test_coalescing() {
    let small_layout = Layout::from_size_align(
        256,
        16,
    )
        .unwrap();

    let large_layout = Layout::from_size_align(
        512,
        16,
    )
        .unwrap();

    let a = unsafe {
        alloc(small_layout)
    };

    let b = unsafe {
        alloc(small_layout)
    };

    let c = unsafe {
        alloc(small_layout)
    };

    assert!(
        !a.is_null()
            && !b.is_null()
            && !c.is_null()
    );

    assert!(
        (a as usize) < (b as usize)
            && (b as usize) < (c as usize)
    );

    let original_a_address = a as usize;

    unsafe {
        write_bytes(a, 0xA1, small_layout.size());
        write_bytes(b, 0xB2, small_layout.size());
        write_bytes(c, 0xC3, small_layout.size());

        verify_bytes(a, small_layout.size(), 0xA1);
        verify_bytes(b, small_layout.size(), 0xB2);
        verify_bytes(c, small_layout.size(), 0xC3);

        // 隣り合う2ブロックを解放する。
        dealloc(a, small_layout);
        dealloc(b, small_layout);
    }

    // 片方だけでは入らないサイズを要求する。
    let merged = unsafe {
        alloc(large_layout)
    };

    assert!(!merged.is_null());

    // First Fitで結合済みブロックが再利用されること。
    assert!(
        merged as usize == original_a_address
    );

    unsafe {
        write_bytes(
            merged,
            0xD4,
            large_layout.size(),
        );

        verify_bytes(
            merged,
            large_layout.size(),
            0xD4,
        );

        verify_bytes(
            c,
            small_layout.size(),
            0xC3,
        );

        dealloc(merged, large_layout);
        dealloc(c, small_layout);
    }
}

// --------------------------------------------------
// Stress Test
// --------------------------------------------------

#[derive(Clone, Copy)]
struct StressAllocation {
    pointer: *mut u8,
    layout: Layout,
    marker: u8,
}

struct Rng {
    state: u64,
}

impl Rng {
    const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    fn next(&mut self) -> u64 {
        let mut value = self.state;

        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;

        self.state = value;

        value
    }
}

fn allocate_random(
    rng: &mut Rng,
    max_size: usize,
) -> StressAllocation {
    const ALIGNMENTS: [usize; 10] = [
        1,
        2,
        4,
        8,
        16,
        32,
        64,
        128,
        256,
        512,
    ];

    let size =
        1 + (rng.next() as usize % max_size);

    let alignment =
        ALIGNMENTS[
            rng.next() as usize % ALIGNMENTS.len()
            ];

    let layout = Layout::from_size_align(
        size,
        alignment,
    )
        .unwrap();

    let pointer = unsafe {
        alloc(layout)
    };

    assert!(!pointer.is_null());

    assert!(
        pointer as usize % alignment == 0
    );

    let marker = rng.next() as u8;

    unsafe {
        write_bytes(pointer, marker, size);
    }

    StressAllocation {
        pointer,
        layout,
        marker,
    }
}

fn verify_record(record: StressAllocation) {
    unsafe {
        verify_bytes(
            record.pointer,
            record.layout.size(),
            record.marker,
        );
    }
}

fn release_record(record: StressAllocation) {
    verify_record(record);

    unsafe {
        dealloc(
            record.pointer,
            record.layout,
        );
    }
}

/// 同時に存在する確保領域が重複していないことを確認する。
fn assert_no_overlaps(
    slots: &[Option<StressAllocation>],
) {
    for i in 0..slots.len() {
        let a = match slots[i] {
            Some(record) => record,
            None => continue,
        };

        let a_start = a.pointer as usize;

        let a_end = a_start
            .checked_add(a.layout.size())
            .unwrap();

        for j in (i + 1)..slots.len() {
            let b = match slots[j] {
                Some(record) => record,
                None => continue,
            };

            let b_start = b.pointer as usize;

            let b_end = b_start
                .checked_add(b.layout.size())
                .unwrap();

            assert!(
                a_end <= b_start
                    || b_end <= a_start
            );
        }
    }
}

fn test_stress() {
    const SLOT_COUNT: usize = 4096;
    const ROUNDS: usize = 2;

    let mut rng = Rng::new(
        0x9E37_79B9_7F4A_7C15,
    );

    let mut slots: Vec<Option<StressAllocation>> =
        vec![None; SLOT_COUNT];

    let mut order: Vec<usize> =
        (0..SLOT_COUNT).collect();

    // ----------------------------------------------
    // 大量同時確保・ランダム解放・再利用
    // ----------------------------------------------

    for _ in 0..ROUNDS {
        // 4096個を同時に確保する。
        for index in 0..SLOT_COUNT {
            slots[index] = Some(
                allocate_random(
                    &mut rng,
                    2048,
                )
            );
        }

        // ユーザー領域同士が重複していないこと。
        assert_no_overlaps(&slots);

        // 全領域の内容を確認する。
        for record in slots.iter().flatten().copied() {
            verify_record(record);
        }

        // 解放順序をランダム化する。
        for index in (1..SLOT_COUNT).rev() {
            let other =
                rng.next() as usize % (index + 1);

            order.swap(index, other);
        }

        // ランダム順で全領域を解放する。
        for index in order.iter().copied() {
            let record = slots[index].take().unwrap();

            release_record(record);
        }

        // 全スロットが空になったことを確認。
        assert!(
            slots.iter().all(|slot| slot.is_none())
        );
    }

    // ----------------------------------------------
    // ランダムな確保・解放の反復
    // ----------------------------------------------

    const CHURN_SLOTS: usize = 1024;
    const CHURN_STEPS: usize = 32_768;

    let mut churn: Vec<Option<StressAllocation>> =
        vec![None; CHURN_SLOTS];

    for step in 0..CHURN_STEPS {
        let index =
            rng.next() as usize % CHURN_SLOTS;

        if let Some(record) = churn[index].take() {
            // 使用中の領域を検証して解放。
            release_record(record);
        } else {
            // 空きスロットに新しい領域を確保。
            churn[index] = Some(
                allocate_random(
                    &mut rng,
                    4096,
                )
            );
        }

        // 定期的にアクティブな領域の重複を検査。
        if step % 4096 == 4095 {
            assert_no_overlaps(&churn);
        }
    }

    // 残っている領域もすべて解放する。
    for slot in churn.iter_mut() {
        if let Some(record) = slot.take() {
            release_record(record);
        }
    }

    assert!(
        churn.iter().all(|slot| slot.is_none())
    );
}

// --------------------------------------------------
// Entry Point
// --------------------------------------------------

pub fn run() {
    test_string();
    test_vec();
    test_box();
    test_zero_sized_types();

    test_alignment();
    test_zeroed();
    test_realloc();

    test_stress();
    test_coalescing();
}
