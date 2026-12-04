mod buffer;
mod controller;
mod scancode;
mod keymap;

pub use controller::InitError;
pub(crate) use crate::keyboard::keymap::InputEvent;

/// PS/2キーボードを初期化する。
pub fn init() -> Result<(), InitError> {
    controller::init()?;

    // PIC側のIRQ1を許可。
    crate::pic::unmask(1);

    Ok(())
}

/// IRQ1の割り込みハンドラから呼び出す。
pub(crate) fn handle_interrupt() {
    let scancode = unsafe {
        controller::read_scancode()
    };

    buffer::push(scancode);
}

/// メインループからスキャンコードを取得する。
pub fn pop_scancode() -> Option<u8> {
    buffer::pop()
}

/// バッファから溢れて破棄されたデータ数。
pub fn dropped_count() -> u64 {
    buffer::dropped_count()
}

/// スキャンコードデコーダとキーマップをまとめたもの。
pub struct Keyboard {
    decoder: scancode::Decoder,
    keymap: keymap::KeyMap,
}

impl Keyboard {
    pub const fn new() -> Self {
        Self {
            decoder: scancode::Decoder::new(),
            keymap: keymap::KeyMap::new(),
        }
    }

    /// リングバッファからキーイベントを取得する。
    ///
    /// 未完成のスキャンコードや修飾キーイベントは内部で処理する。
    pub fn pop_event(&mut self) -> Option<InputEvent> {
        loop {
            let scancode = buffer::pop()?;

            let key_event = match self.decoder.feed(scancode) {
                Some(event) => event,
                None => continue,
            };

            if let Some(event) = self.keymap.process(key_event) {
                return Some(event);
            }
        }
    }

    pub fn keymap(&self) -> &keymap::KeyMap {
        &self.keymap
    }
}