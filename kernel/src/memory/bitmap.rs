
/// ビットマップ操作。
///
/// ビット番号 0 は byte[0] の最下位ビットに対応する。
/// つまり、1 byte に 8 bit を格納する LSB-first 形式。

/// 指定したビット数を格納するために必要な byte 数を返す。
///
/// オーバーフローが発生する場合は None。
pub(super) fn byte_size(bit_count: usize) -> Option<usize> {
    let whole_bytes = bit_count / 8;

    if bit_count % 8 == 0 {
        Some(whole_bytes)
    } else {
        whole_bytes.checked_add(1)
    }
}

/// ビットマップが指定したビット数を格納できるか確認する。
fn has_capacity(bitmap: &[u8], bit_count: usize) -> bool {
    match bitmap.len().checked_mul(8) {
        Some(capacity) => bit_count <= capacity,
        None => false,
    }
}

/// 指定したビットの値を取得する。
///
/// 範囲外、またはビットマップの容量不足なら None。
pub(super) fn get(
    bitmap: &[u8],
    bit_count: usize,
    index: usize,
) -> Option<bool> {
    if index >= bit_count || !has_capacity(bitmap, bit_count) {
        return None;
    }

    let byte_index = index / 8;
    let bit_offset = index % 8;
    let mask = 1u8 << bit_offset;

    Some((bitmap[byte_index] & mask) != 0)
}

/// 指定したビットを 1 にする。
///
/// 範囲外、またはビットマップの容量不足なら None。
pub(super) fn set(
    bitmap: &mut [u8],
    bit_count: usize,
    index: usize,
) -> Option<()> {
    if index >= bit_count || !has_capacity(bitmap, bit_count) {
        return None;
    }

    let byte_index = index / 8;
    let bit_offset = index % 8;
    let mask = 1u8 << bit_offset;

    bitmap[byte_index] |= mask;

    Some(())
}

/// 指定したビットを 0 にする。
///
/// 範囲外、またはビットマップの容量不足なら None。
pub(super) fn clear(
    bitmap: &mut [u8],
    bit_count: usize,
    index: usize,
) -> Option<()> {
    if index >= bit_count || !has_capacity(bitmap, bit_count) {
        return None;
    }

    let byte_index = index / 8;
    let bit_offset = index % 8;
    let mask = 1u8 << bit_offset;

    bitmap[byte_index] &= !mask;

    Some(())
}

/// 指定位置以降から、連続した 0 のビット領域を検索する。
///
/// `required_bits` 個以上連続した空き領域があれば、
/// その先頭のビット番号を返す。
///
/// 空きビットは 0、使用中ビットは 1 とする。
///
/// `required_bits` が 0 の場合や、領域が見つからない場合は None。
pub(super) fn find_free_run(
    bitmap: &[u8],
    bit_count: usize,
    required_bits: usize,
    start_at: usize,
) -> Option<usize> {
    if required_bits == 0 || !has_capacity(bitmap, bit_count) {
        return None;
    }

    let last_start = bit_count.checked_sub(required_bits)?;

    if start_at > last_start {
        return None;
    }

    let mut run_start = 0usize;
    let mut run_length = 0usize;

    for index in start_at..bit_count {
        let byte_index = index / 8;
        let bit_offset = index % 8;
        let mask = 1u8 << bit_offset;

        let occupied = (bitmap[byte_index] & mask) != 0;

        if occupied {
            run_length = 0;
            continue;
        }

        if run_length == 0 {
            run_start = index;
        }

        run_length += 1;

        if run_length == required_bits {
            return Some(run_start);
        }
    }

    None
}

/// 指定したビット数の範囲内にある 1 のビット数を数える。
///
/// 最後の byte にある範囲外のビットは数えない。
pub(super) fn count_set(
    bitmap: &[u8],
    bit_count: usize,
) -> Option<usize> {
    if !has_capacity(bitmap, bit_count) {
        return None;
    }

    let full_bytes = bit_count / 8;
    let remaining_bits = bit_count % 8;

    let mut count = 0usize;

    for byte in &bitmap[..full_bytes] {
        count += byte.count_ones() as usize;
    }

    if remaining_bits != 0 {
        let mask = ((1u16 << remaining_bits) - 1) as u8;
        count += (bitmap[full_bytes] & mask).count_ones() as usize;
    }

    Some(count)
}


/// 指定範囲のビットをすべて 1 にする。
///
/// length が 0 の場合は何もしない。
/// 範囲外、または容量不足なら None。
pub(super) fn set_range(
    bitmap: &mut [u8],
    bit_count: usize,
    start: usize,
    length: usize,
) -> Option<()> {
    if !has_capacity(bitmap, bit_count) {
        return None;
    }

    let end = start.checked_add(length)?;

    if start > bit_count || end > bit_count {
        return None;
    }

    if length == 0 {
        return Some(());
    }

    let first_byte = start / 8;
    let last_byte = (end - 1) / 8;

    for byte_index in first_byte..=last_byte {
        let low = if byte_index == first_byte {
            start % 8
        } else {
            0
        };

        let high = if byte_index == last_byte {
            (end - 1) % 8 + 1
        } else {
            8
        };

        let width = high - low;
        let mask = (((1u16 << width) - 1) as u8) << low;

        bitmap[byte_index] |= mask;
    }

    Some(())
}

/// 指定範囲のビットをすべて 0 にする。
///
/// length が 0 の場合は何もしない。
/// 範囲外、または容量不足なら None。
pub(super) fn clear_range(
    bitmap: &mut [u8],
    bit_count: usize,
    start: usize,
    length: usize,
) -> Option<()> {
    if !has_capacity(bitmap, bit_count) {
        return None;
    }

    let end = start.checked_add(length)?;

    if start > bit_count || end > bit_count {
        return None;
    }

    if length == 0 {
        return Some(());
    }

    let first_byte = start / 8;
    let last_byte = (end - 1) / 8;

    for byte_index in first_byte..=last_byte {
        let low = if byte_index == first_byte {
            start % 8
        } else {
            0
        };

        let high = if byte_index == last_byte {
            (end - 1) % 8 + 1
        } else {
            8
        };

        let width = high - low;
        let mask = (((1u16 << width) - 1) as u8) << low;

        bitmap[byte_index] &= !mask;
    }

    Some(())
}

/// 指定範囲のビットがすべて 1 か確認する。
pub(super) fn range_is_set(
    bitmap: &[u8],
    bit_count: usize,
    start: usize,
    length: usize,
) -> Option<bool> {
    if !has_capacity(bitmap, bit_count) {
        return None;
    }

    let end = start.checked_add(length)?;

    if start > bit_count || end > bit_count {
        return None;
    }

    if length == 0 {
        return Some(true);
    }

    let first_byte = start / 8;
    let last_byte = (end - 1) / 8;

    for byte_index in first_byte..=last_byte {
        let low = if byte_index == first_byte {
            start % 8
        } else {
            0
        };

        let high = if byte_index == last_byte {
            (end - 1) % 8 + 1
        } else {
            8
        };

        let width = high - low;
        let mask = (((1u16 << width) - 1) as u8) << low;

        if bitmap[byte_index] & mask != mask {
            return Some(false);
        }
    }

    Some(true)
}


/// 指定範囲のビットがすべて 0 か確認する。
pub(super) fn range_is_clear(
    bitmap: &[u8],
    bit_count: usize,
    start: usize,
    length: usize,
) -> Option<bool> {
    let end = start.checked_add(length)?;

    if !has_capacity(bitmap, bit_count)
        || start > bit_count
        || end > bit_count
    {
        return None;
    }

    for index in start..end {
        if get(bitmap, bit_count, index)? {
            return Some(false);
        }
    }

    Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_byte_size() {
        assert_eq!(byte_size(0), Some(0));
        assert_eq!(byte_size(1), Some(1));
        assert_eq!(byte_size(8), Some(1));
        assert_eq!(byte_size(9), Some(2));
        assert_eq!(byte_size(16), Some(2));
        assert_eq!(byte_size(17), Some(3));
    }

    #[test]
    fn test_get_set_clear() {
        let mut bitmap = [0u8; 2];

        assert_eq!(get(&bitmap, 9, 0), Some(false));

        assert_eq!(set(&mut bitmap, 9, 0), Some(()));
        assert_eq!(get(&bitmap, 9, 0), Some(true));

        assert_eq!(set(&mut bitmap, 9, 8), Some(()));
        assert_eq!(get(&bitmap, 9, 8), Some(true));

        assert_eq!(clear(&mut bitmap, 9, 0), Some(()));
        assert_eq!(get(&bitmap, 9, 0), Some(false));

        assert_eq!(get(&bitmap, 9, 9), None);
        assert_eq!(set(&mut bitmap, 9, 9), None);
    }

    #[test]
    fn test_find_free_run() {
        let bitmap = [
            0b1110_0011,
            0b1111_1110,
        ];

        assert_eq!(find_free_run(&bitmap, 16, 3, 0), Some(2));
        assert_eq!(find_free_run(&bitmap, 16, 1, 5), Some(8));
        assert_eq!(find_free_run(&bitmap, 16, 2, 8), None);
        assert_eq!(find_free_run(&bitmap, 16, 0, 0), None);
    }

    #[test]
    fn test_count_set() {
        let bitmap = [0b1111_1111, 0b1111_1111];

        assert_eq!(count_set(&bitmap, 0), Some(0));
        assert_eq!(count_set(&bitmap, 5), Some(5));
        assert_eq!(count_set(&bitmap, 8), Some(8));
        assert_eq!(count_set(&bitmap, 9), Some(9));
        assert_eq!(count_set(&bitmap, 16), Some(16));
    }

    #[test]
    fn test_insufficient_capacity() {
        let bitmap = [0u8; 1];

        assert_eq!(get(&bitmap, 9, 0), None);
        assert_eq!(count_set(&bitmap, 9), None);
        assert_eq!(find_free_run(&bitmap, 9, 1, 0), None);
    }

    #[test]
    fn test_range_operations() {
        let mut bitmap = [0u8; 2];

        // bit 6 から 5 bit を 1 にする。
        assert_eq!(set_range(&mut bitmap, 16, 6, 5), Some(()));

        assert_eq!(bitmap[0], 0b1100_0000);
        assert_eq!(bitmap[1], 0b0000_0111);

        assert_eq!(range_is_set(&bitmap, 16, 6, 5), Some(true));
        assert_eq!(range_is_clear(&bitmap, 16, 6, 5), Some(false));

        // 同じ範囲を 0 に戻す。
        assert_eq!(clear_range(&mut bitmap, 16, 6, 5), Some(()));

        assert_eq!(bitmap, [0, 0]);
        assert_eq!(range_is_clear(&bitmap, 16, 6, 5), Some(true));
    }

    #[test]
    fn test_range_bounds() {
        let mut bitmap = [0u8; 1];

        assert_eq!(set_range(&mut bitmap, 8, 0, 9), None);
        assert_eq!(clear_range(&mut bitmap, 8, 7, 2), None);
        assert_eq!(range_is_set(&bitmap, 8, 8, 1), None);

        // 0 bit の範囲は有効な空範囲として扱う。
        assert_eq!(set_range(&mut bitmap, 8, 8, 0), Some(()));
        assert_eq!(range_is_set(&bitmap, 8, 8, 0), Some(true));
    }
}
