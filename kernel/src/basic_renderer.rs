//TekitouOS/kernel/src/basic_renderer.rs
use crate::BootInfo;

#[derive(Clone, Copy)]
pub enum ScreenColor {
    Black,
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

/// フレームバッファ上のピクセル位置を取得する。
fn framebuffer_index(
    info: &BootInfo,
    x: usize,
    y: usize,
) -> Option<usize> {
    let width = info.framebuffer_width as usize;
    let height = info.framebuffer_height as usize;
    let pitch = info.pixels_per_scan_line as usize;

    if info.framebuffer_base == 0
        || info.framebuffer_size == 0
        || pitch < width
        || x >= width
        || y >= height
    {
        return None;
    }

    let index = y.checked_mul(pitch)?
        .checked_add(x)?;

    let byte_offset = (index as u64).checked_mul(4)?;
    let end = byte_offset.checked_add(4)?;

    if end > info.framebuffer_size
        || info.framebuffer_base.checked_add(end).is_none()
    {
        return None;
    }

    Some(index)
}

/// 1ピクセルを描画する。
pub fn draw_pixel(
    info: &BootInfo,
    x: usize,
    y: usize,
    color: ScreenColor,
) -> bool {
    let pixel = match get_pixel_value(info, color) {
        Some(value) => value,
        None => return false,
    };

    let index = match framebuffer_index(info, x, y) {
        Some(value) => value,
        None => return false,
    };

    let framebuffer = info.framebuffer_base as *mut u32;

    unsafe {
        framebuffer.wrapping_add(index)
            .write_volatile(pixel);
    }

    true
}

/// 矩形を塗りつぶす。画面外にはみ出した部分はクリップする。
pub fn fill_rect(
    info: &BootInfo,
    x: usize,
    y: usize,
    rect_width: usize,
    rect_height: usize,
    color: ScreenColor,
) -> bool {
    if rect_width == 0 || rect_height == 0 {
        return true;
    }

    if get_pixel_value(info, color).is_none() {
        return false;
    }

    let screen_width = info.framebuffer_width as usize;
    let screen_height = info.framebuffer_height as usize;

    let x_end = x.saturating_add(rect_width).min(screen_width);
    let y_end = y.saturating_add(rect_height).min(screen_height);

    for py in y.min(screen_height)..y_end {
        for px in x.min(screen_width)..x_end {
            if !draw_pixel(info, px, py, color) {
                return false;
            }
        }
    }

    true
}

/// 16ドットフォントのグリフを描画する。
///
/// bitmapは1行16bit、bit15が左端。
/// widthは8または16。
/// background=Noneの場合は背景を変更しない。
pub fn draw_glyph(
    info: &BootInfo,
    x: usize,
    y: usize,
    width: usize,
    bitmap: &[u16; 16],
    foreground: ScreenColor,
    background: Option<ScreenColor>,
) -> bool {
    if width != 8 && width != 16 {
        return false;
    }

    if get_pixel_value(info, foreground).is_none() {
        return false;
    }

    if let Some(bg) = background {
        if get_pixel_value(info, bg).is_none() {
            return false;
        }
    }

    let screen_width = info.framebuffer_width as usize;
    let screen_height = info.framebuffer_height as usize;

    for row in 0..16 {
        let py = y.saturating_add(row);

        if py >= screen_height {
            continue;
        }

        for col in 0..width {
            let px = x.saturating_add(col);

            if px >= screen_width {
                continue;
            }

            let mask = 1u16 << (15 - col);
            let enabled = bitmap[row] & mask != 0;

            let color = if enabled {
                Some(foreground)
            } else {
                background
            };

            if let Some(color) = color {
                if !draw_pixel(info, px, py, color) {
                    return false;
                }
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
                ScreenColor::Black => Some(0),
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
                ScreenColor::Black => Some(0),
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
