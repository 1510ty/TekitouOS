use crate::console;
use crate::keyboard::InputEvent;

const BUFFER_SIZE: usize = 256;
const TAB_WIDTH: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineStatus {
    Editing,
    Submitted,
}

pub struct LineEditor {
    buffer: [u8; BUFFER_SIZE],
    len: usize,
}

impl LineEditor {
    pub const fn new() -> Self {
        Self {
            buffer: [0; BUFFER_SIZE],
            len: 0,
        }
    }

    /// キーボードイベントを処理する。
    pub fn process(
        &mut self,
        event: InputEvent,
    ) -> LineStatus {
        match event {
            InputEvent::Character(ch) => {
                // 制御文字は通常入力として扱わない。
                if !ch.is_control() {
                    self.insert_char(ch);
                }
            }

            InputEvent::Backspace => {
                self.backspace();
            }

            InputEvent::Enter => {
                console::write_char('\n');

                return LineStatus::Submitted;
            }

            InputEvent::Tab => {
                self.insert_tab();
            }

            InputEvent::Escape => {
                self.erase_input();
            }

            // 現段階では未対応。
            InputEvent::ArrowUp
            | InputEvent::ArrowDown
            | InputEvent::ArrowLeft
            | InputEvent::ArrowRight
            | InputEvent::Home
            | InputEvent::End
            | InputEvent::PageUp
            | InputEvent::PageDown
            | InputEvent::Insert
            | InputEvent::Delete
            | InputEvent::Function(_)
            | InputEvent::Ime(_)
            | InputEvent::PrintScreen
            | InputEvent::Pause
            | InputEvent::Break => {}
        }

        LineStatus::Editing
    }

    /// Unicode文字を追加する。
    fn insert_char(&mut self, ch: char) -> bool {
        let mut encoded = [0u8; 4];

        let bytes = ch.encode_utf8(&mut encoded).as_bytes();

        if self.len + bytes.len() > BUFFER_SIZE {
            return false;
        }

        self.buffer[self.len..self.len + bytes.len()]
            .copy_from_slice(bytes);

        self.len += bytes.len();

        console::write_char(ch);

        true
    }

    /// Tabを4つのスペースとして挿入する。
    fn insert_tab(&mut self) {
        for _ in 0..TAB_WIDTH {
            if !self.insert_char(' ') {
                break;
            }
        }
    }

    /// 直前のUnicode文字を削除する。
    fn backspace(&mut self) -> bool {
        if self.len == 0 {
            return false;
        }

        let new_len = self.as_str()
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index);

        self.len = new_len;

        console::backspace();

        true
    }

    /// 入力中の文字をすべて画面から削除する。
    fn erase_input(&mut self) {
        while self.backspace() {}
    }

    /// 確定済みの入力をリセットする。
    ///
    /// 画面上の文字は削除しない。
    pub fn clear(&mut self) {
        self.len = 0;
    }

    /// 現在の入力文字列を取得する。
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buffer[..self.len])
            .unwrap_or("")
    }

    /// 入力データのバイト数。
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn is_full(&self) -> bool {
        self.len == BUFFER_SIZE
    }
}