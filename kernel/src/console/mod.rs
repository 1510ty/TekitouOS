use core::cell::UnsafeCell;
use core::fmt::{self, Write};
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::BootInfo;
use crate::basic_renderer::{
    self,
    ScreenColor,
};
use crate::font::{self, Font, FontError, Glyph};

const FONT_WIDTH: usize = 16;
const FONT_HEIGHT: usize = 16;

static INITIALIZED: AtomicBool = AtomicBool::new(false);

struct ConsoleStorage(
    UnsafeCell<MaybeUninit<Console>>
);

// 初期化はカーネル起動時に1回だけ。
// コンソールへのアクセスは現在の単一コア環境で行う。
unsafe impl Sync for ConsoleStorage {}

static CONSOLE: ConsoleStorage =
    ConsoleStorage(UnsafeCell::new(MaybeUninit::uninit()));

#[derive(Debug, Clone, Copy)]
pub enum InitError {
    AlreadyInitialized,
    InvalidFramebuffer,
    Font(FontError),
}

struct Console {
    info: &'static BootInfo,

    font: Font<'static>,

    foreground: ScreenColor,
    background: ScreenColor,

    cursor_x: usize,
    cursor_row: usize,

    screen_width: usize,
    rows: usize,

    history: [GlyphPosition; HISTORY_CAPACITY],
    history_len: usize,
}

const HISTORY_CAPACITY: usize = 256;

#[derive(Clone, Copy)]
struct GlyphPosition {
    x: usize,
    row: usize,
    width: usize,
}

const EMPTY_GLYPH_POSITION: GlyphPosition = GlyphPosition {
    x: 0,
    row: 0,
    width: 0,
};

/// コンソールを初期化する。
pub fn init(info: &'static BootInfo) -> Result<(), InitError> {
    if INITIALIZED.load(Ordering::Acquire) {
        return Err(InitError::AlreadyInitialized);
    }

    let width = info.framebuffer_width as usize;
    let height = info.framebuffer_height as usize;

    if width == 0 || height < FONT_HEIGHT {
        return Err(InitError::InvalidFramebuffer);
    }

    let font = font::load_builtin()
        .map_err(InitError::Font)?;

    let foreground = ScreenColor::White;
    let background = ScreenColor::Black;

    if !basic_renderer::fill_screen(info, background) {
        return Err(InitError::InvalidFramebuffer);
    }

    let console = Console {
        info,
        font,

        foreground,
        background,

        cursor_x: 0,
        cursor_row: 0,

        screen_width: width,
        rows: height / FONT_HEIGHT,

        history: [EMPTY_GLYPH_POSITION; HISTORY_CAPACITY],
        history_len: 0,
    };

    unsafe {
        (*CONSOLE.0.get()).write(console);
    }

    INITIALIZED.store(true, Ordering::Release);

    Ok(())
}

/// 初期化済みのコンソールにアクセスする。
fn with_console<R>(
    f: impl FnOnce(&mut Console) -> R,
) -> Option<R> {
    if !INITIALIZED.load(Ordering::Acquire) {
        return None;
    }

    unsafe {
        let console =
            (*CONSOLE.0.get()).assume_init_mut();

        Some(f(console))
    }
}

// ---- 文字出力 ----

impl Console {
    fn put_char(&mut self, ch: char) {
        match ch {
            '\n' => {
                self.newline();
            }

            '\r' => {
                self.cursor_x = 0;
            }

            '\t' => {
                for _ in 0..4 {
                    self.put_printable(' ');
                }
            }

            ch if ch.is_control() => {
                // その他の制御文字は無視する。
            }

            ch => {
                self.put_printable(ch);
            }
        }
    }

    fn put_printable(&mut self, ch: char) {
        // 指定された文字を検索。
        // 見つからなければASCIIの '?' を使用する。
        let glyph = self.font
            .get_glyph(ch as u32)
            .or_else(|| self.font.get_glyph('?' as u32));

        let Some(glyph) = glyph else {
            return;
        };

        self.draw_glyph(glyph);
    }

    fn draw_glyph(&mut self, glyph: Glyph) {
        let width = glyph.width as usize;

        if width != 8 && width != 16 {
            return;
        }

        if width > self.screen_width {
            return;
        }

        // 右端を超える場合は次の行へ。
        if self.cursor_x.saturating_add(width) > self.screen_width {
            self.newline();
        }

        let y = self.cursor_row * FONT_HEIGHT;

        let position = GlyphPosition {
            x: self.cursor_x,
            row: self.cursor_row,
            width,
        };

        if basic_renderer::draw_glyph(
            self.info,
            self.cursor_x,
            y,
            width,
            &glyph.bitmap,
            self.foreground,
            Some(self.background),
        ) {
            self.remember_glyph(position);
            self.cursor_x += width;
        }
    }

    // ---- 改行・スクロール ----

    fn newline(&mut self) {
        self.cursor_x = 0;

        if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        } else {
            self.scroll_up();
        }
    }

    fn scroll_up(&mut self) {
        let usable_height = self.rows * FONT_HEIGHT;

        if usable_height == 0 {
            return;
        }

        let width = self.screen_width;
        let pitch = self.info.pixels_per_scan_line as usize;

        let framebuffer =
            self.info.framebuffer_base as *mut u32;

        // 16ピクセル上へ移動。
        for y in 0..usable_height.saturating_sub(FONT_HEIGHT) {
            let src_row = (y + FONT_HEIGHT) * pitch;
            let dst_row = y * pitch;

            for x in 0..width {
                let src = framebuffer.wrapping_add(src_row + x);
                let dst = framebuffer.wrapping_add(dst_row + x);

                unsafe {
                    dst.write_volatile(src.read_volatile());
                }
            }
        }

        // 最下行を消去。
        let _ = basic_renderer::fill_rect(
            self.info,
            0,
            usable_height - FONT_HEIGHT,
            width,
            FONT_HEIGHT,
            self.background,
        );

        // 描画履歴の座標もスクロールに合わせる。
        let mut retained = 0;

        for i in 0..self.history_len {
            let mut position = self.history[i];

            // 最上段にあった文字は画面外へ出た。
            if position.row == 0 {
                continue;
            }

            position.row -= 1;

            self.history[retained] = position;
            retained += 1;
        }

        self.history_len = retained;

        self.cursor_x = 0;
        self.cursor_row = self.rows - 1;
    }

    fn remember_glyph(&mut self, position: GlyphPosition) {
        // 履歴が満杯なら最も古い1文字を破棄。
        if self.history_len == HISTORY_CAPACITY {
            for i in 1..HISTORY_CAPACITY {
                self.history[i - 1] = self.history[i];
            }

            self.history_len -= 1;
        }

        self.history[self.history_len] = position;
        self.history_len += 1;
    }

    /// 直前に描画した1文字を削除する。
    fn backspace(&mut self) -> bool {
        if self.history_len == 0 {
            return false;
        }

        let position = self.history[self.history_len - 1];

        let y = position.row * FONT_HEIGHT;

        // 文字が描画されていた領域を背景色で消去。
        if !basic_renderer::fill_rect(
            self.info,
            position.x,
            y,
            position.width,
            FONT_HEIGHT,
            self.background,
        ) {
            return false;
        }

        self.history_len -= 1;

        // 描画前の位置へカーソルを戻す。
        self.cursor_x = position.x;
        self.cursor_row = position.row;

        true
    }
}

// ---- fmt::Write ----

impl Write for Console {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for ch in s.chars() {
            self.put_char(ch);
        }

        Ok(())
    }
}

// ---- 公開API ----

/// フォーマット済み文字列を描画する。
pub fn _print(args: fmt::Arguments<'_>) {
    // 常にシリアルへ出力
    crate::serial::_print(args);

    if !INITIALIZED.load(Ordering::Acquire) {
        return;
    }

    unsafe {
        let console =
            (*CONSOLE.0.get()).assume_init_mut();

        let _ = console.write_fmt(args);
    }
}

/// 文字色と背景色を変更する。
///
/// すでに描画されている文字には影響しない。
pub fn set_colors(
    foreground: ScreenColor,
    background: ScreenColor,
) {
    let _ = with_console(|console| {
        console.foreground = foreground;
        console.background = background;
    });
}

/// 文字色だけを変更する。
pub fn set_foreground(color: ScreenColor) {
    let _ = with_console(|console| {
        console.foreground = color;
    });
}

/// 背景色だけを変更する。
pub fn set_background(color: ScreenColor) {
    let _ = with_console(|console| {
        console.background = color;
    });
}

/// 画面を背景色で塗りつぶしてカーソルを初期化する。
pub fn clear() -> bool {
    with_console(|console| {
        if !basic_renderer::fill_screen(
            console.info,
            console.background,
        ) {
            return false;
        }

        console.cursor_x = 0;
        console.cursor_row = 0;
        console.history_len = 0;

        true
    })
        .unwrap_or(false)
}

/// 1文字を出力する。
pub fn write_char(ch: char) {
    let _ = with_console(|console| {
        console.put_char(ch);
    });
}

/// 文字列を出力する。
pub fn write_str(s: &str) {
    let _ = with_console(|console| {
        for ch in s.chars() {
            console.put_char(ch);
        }
    });
}

/// 直前の文字を削除する。
pub fn backspace() -> bool {
    with_console(|console| {
        console.backspace()
    })
        .unwrap_or(false)
}

/// 現在のカーソル位置を取得する。
///
/// 戻り値は (x, y) のピクセル座標。
pub fn get_cursor() -> Option<(usize, usize)> {
    with_console(|console| {
        (
            console.cursor_x,
            console.cursor_row * FONT_HEIGHT,
        )
    })
}

/// カーソル位置を変更する。
///
/// xはピクセル座標、yは16ピクセル単位の行位置。
/// 位置変更後は古い描画履歴を破棄する。
pub fn set_cursor(x: usize, y: usize) -> bool {
    with_console(|console| {
        let usable_height = console.rows * FONT_HEIGHT;

        if x > console.screen_width
            || y >= usable_height
            || y % FONT_HEIGHT != 0
        {
            return false;
        }

        console.cursor_x = x;
        console.cursor_row = y / FONT_HEIGHT;

        console.history_len = 0;

        true
    })
        .unwrap_or(false)
}