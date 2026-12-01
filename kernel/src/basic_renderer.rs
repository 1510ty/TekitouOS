use crate::BootInfo;

#[derive(Clone, Copy)]
pub enum ScreenColor {
    White,
    Green,
    Red,
    Blue,
    Yellow,
    Cyan,
    Magenta,
}



pub fn fill_screen(info: &BootInfo, color: ScreenColor) -> bool {
    let width = info.framebuffer_width as usize;
    let height = info.framebuffer_height as usize;
    let pitch = info.pixels_per_scan_line as usize;

    // 基本情報の検証
    if info.framebuffer_base == 0
        || info.framebuffer_size == 0
        || width == 0
        || height == 0
        || pitch < width
    {
        return false;
    }

    // ピクセル値を決定
    let pixel = match get_pixel_value(info, color) {
        Some(value) => value,
        None => return false,
    };

    // 必要なフレームバッファサイズを計算
    let required_bytes = match (pitch as u64)
        .checked_mul(height as u64)
        .and_then(|pixels| pixels.checked_mul(4))
    {
        Some(size) => size,
        None => return false,
    };

    if required_bytes > info.framebuffer_size
        || info.framebuffer_base.checked_add(required_bytes).is_none()
    {
        return false;
    }

    let framebuffer =
        info.framebuffer_base as usize as *mut u32;

    // 画面全体を塗りつぶす
    for y in 0..height {
        let row = y * pitch;

        for x in 0..width {
            unsafe {
                framebuffer
                    .add(row + x)
                    .write_volatile(pixel);
            }
        }
    }

    true
}



/// GOPのピクセル形式に応じた32bitピクセル値を生成する。
fn get_pixel_value(
    info: &BootInfo,
    color: ScreenColor,
) -> Option<u32> {
    match info.pixel_format {
        // PixelRedGreenBlueReserved8BitPerColor
        // PixelBlueGreenRedReserved8BitPerColor
        // 白と緑はどちらの形式でも同じ値になる。
        0 | 1 => {
            let (red, green, blue) = if info.pixel_format == 0 {
                (0x0000_00FF, 0x0000_FF00, 0x00FF_0000)
            } else {
                (0x00FF_0000, 0x0000_FF00, 0x0000_00FF)
            };

            match color {
                ScreenColor::White => Some(red | green | blue),
                ScreenColor::Green => Some(green),
                ScreenColor::Red => Some(red),
                ScreenColor::Blue => Some(blue),
                ScreenColor::Yellow => Some(red | green),
                ScreenColor::Cyan => Some(green | blue),
                ScreenColor::Magenta => Some(red | blue),
            }
        }

        // PixelBitMask
        2 => {
            let [red, green, blue, reserved] =
                info.pixel_information;

            // RGB各マスクが存在することを確認
            if red == 0 || green == 0 || blue == 0 {
                return None;
            }

            // 各マスクのビットが重複していないことを確認
            let masks = [red, green, blue, reserved];

            for i in 0..masks.len() {
                for j in (i + 1)..masks.len() {
                    if masks[i] & masks[j] != 0 {
                        return None;
                    }
                }
            }

            match color {
                ScreenColor::White => Some(red | green | blue),
                ScreenColor::Green => Some(green),
                ScreenColor::Red => Some(red),
                ScreenColor::Blue => Some(blue),
                ScreenColor::Yellow => Some(red | green),
                ScreenColor::Cyan => Some(green | blue),
                ScreenColor::Magenta => Some(red | blue),
            }
        }

        // PixelBltOnlyなどは非対応
        _ => None,
    }
}
