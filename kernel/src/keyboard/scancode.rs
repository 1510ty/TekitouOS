#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Escape,

    Digit(u8),
    Letter(u8),

    Minus,
    Caret,
    Yen,
    At,
    LeftBracket,
    RightBracket,
    Semicolon,
    Colon,
    JisBackslash,
    Comma,
    Period,
    Slash,

    Backspace,
    Tab,
    Enter,
    Space,

    LeftShift,
    RightShift,
    LeftCtrl,
    RightCtrl,
    LeftAlt,
    RightAlt,

    CapsLock,
    NumLock,
    ScrollLock,

    Function(u8),

    KeypadDigit(u8),
    KeypadDecimal,
    KeypadAdd,
    KeypadSubtract,
    KeypadMultiply,
    KeypadDivide,

    Kana,
    HalfWidth,
    Convert,
    NonConvert,

    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,

    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,

    LeftGui,
    RightGui,
    Menu,

    PrintScreen,
    Pause,
    Break,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: Key,
    pub pressed: bool,
}

#[derive(Clone, Copy)]
enum DecodeState {
    Normal,
    E0,

    PrintMakeE0,
    PrintMakeCode,

    PrintBreakE0,
    PrintBreakCode,

    Pause(usize),
}

pub struct Decoder {
    state: DecodeState,
}

const PAUSE_SEQUENCE: [u8; 5] = [
    0x1D,
    0x45,
    0xE1,
    0x9D,
    0xC5,
];

impl Decoder {
    pub const fn new() -> Self {
        Self {
            state: DecodeState::Normal,
        }
    }

    /// 受信した1バイトを解析する。
    ///
    /// 1バイトでイベントが完成しない場合はNone。
    pub fn feed(&mut self, byte: u8) -> Option<KeyEvent> {
        let mut current = Some(byte);

        while let Some(byte) = current.take() {
            match self.state {
                DecodeState::Normal => {
                    match byte {
                        0xE0 => {
                            self.state = DecodeState::E0;
                        }

                        0xE1 => {
                            self.state = DecodeState::Pause(0);
                        }

                        _ => {
                            return decode_key(byte, false);
                        }
                    }
                }

                DecodeState::E0 => {
                    match byte {
                        0x2A => {
                            // Print Screen Makeのfake Shift
                            self.state = DecodeState::PrintMakeE0;
                        }

                        0xB7 => {
                            // Print Screen Breakのfake Shift
                            self.state = DecodeState::PrintBreakE0;
                        }

                        _ => {
                            self.state = DecodeState::Normal;

                            return decode_key(byte, true);
                        }
                    }
                }

                DecodeState::PrintMakeE0 => {
                    if byte == 0xE0 {
                        self.state = DecodeState::PrintMakeCode;
                    } else {
                        self.state = DecodeState::Normal;
                        current = Some(byte);
                    }
                }

                DecodeState::PrintMakeCode => {
                    self.state = DecodeState::Normal;

                    if byte == 0x37 {
                        return Some(KeyEvent {
                            key: Key::PrintScreen,
                            pressed: true,
                        });
                    }

                    current = Some(byte);
                }

                DecodeState::PrintBreakE0 => {
                    if byte == 0xE0 {
                        self.state = DecodeState::PrintBreakCode;
                    } else {
                        self.state = DecodeState::Normal;
                        current = Some(byte);
                    }
                }

                DecodeState::PrintBreakCode => {
                    self.state = DecodeState::Normal;

                    if byte == 0xAA {
                        return Some(KeyEvent {
                            key: Key::PrintScreen,
                            pressed: false,
                        });
                    }

                    current = Some(byte);
                }

                DecodeState::Pause(index) => {
                    if byte == PAUSE_SEQUENCE[index] {
                        if index + 1 == PAUSE_SEQUENCE.len() {
                            self.state = DecodeState::Normal;

                            return Some(KeyEvent {
                                key: Key::Pause,
                                pressed: true,
                            });
                        }

                        self.state = DecodeState::Pause(index + 1);
                    } else {
                        self.state = DecodeState::Normal;
                        current = Some(byte);
                    }
                }
            }
        }

        None
    }
}

fn decode_key(
    scancode: u8,
    extended: bool,
) -> Option<KeyEvent> {
    let pressed = scancode & 0x80 == 0;
    let code = scancode & 0x7F;

    let key = if extended {
        match code {
            0x1C => Key::Enter,
            0x1D => Key::RightCtrl,
            0x35 => Key::KeypadDivide,
            0x37 => Key::PrintScreen,
            0x38 => Key::RightAlt,

            0x46 => Key::Break,

            0x47 => Key::Home,
            0x48 => Key::ArrowUp,
            0x49 => Key::PageUp,
            0x4B => Key::ArrowLeft,
            0x4D => Key::ArrowRight,
            0x4F => Key::End,
            0x50 => Key::ArrowDown,
            0x51 => Key::PageDown,
            0x52 => Key::Insert,
            0x53 => Key::Delete,

            0x5B => Key::LeftGui,
            0x5C => Key::RightGui,
            0x5D => Key::Menu,

            _ => return None,
        }
    } else {
        match code {
            0x01 => Key::Escape,

            0x02 => Key::Digit(1),
            0x03 => Key::Digit(2),
            0x04 => Key::Digit(3),
            0x05 => Key::Digit(4),
            0x06 => Key::Digit(5),
            0x07 => Key::Digit(6),
            0x08 => Key::Digit(7),
            0x09 => Key::Digit(8),
            0x0A => Key::Digit(9),
            0x0B => Key::Digit(0),

            0x0C => Key::Minus,
            0x0D => Key::Caret,
            0x0E => Key::Backspace,
            0x0F => Key::Tab,

            0x10 => Key::Letter(b'q'),
            0x11 => Key::Letter(b'w'),
            0x12 => Key::Letter(b'e'),
            0x13 => Key::Letter(b'r'),
            0x14 => Key::Letter(b't'),
            0x15 => Key::Letter(b'y'),
            0x16 => Key::Letter(b'u'),
            0x17 => Key::Letter(b'i'),
            0x18 => Key::Letter(b'o'),
            0x19 => Key::Letter(b'p'),

            0x1A => Key::At,
            0x1B => Key::LeftBracket,

            0x1C => Key::Enter,
            0x1D => Key::LeftCtrl,

            0x1E => Key::Letter(b'a'),
            0x1F => Key::Letter(b's'),
            0x20 => Key::Letter(b'd'),
            0x21 => Key::Letter(b'f'),
            0x22 => Key::Letter(b'g'),
            0x23 => Key::Letter(b'h'),
            0x24 => Key::Letter(b'j'),
            0x25 => Key::Letter(b'k'),
            0x26 => Key::Letter(b'l'),

            0x27 => Key::Semicolon,
            0x28 => Key::Colon,
            0x29 => Key::HalfWidth,

            0x2A => Key::LeftShift,
            0x2B => Key::RightBracket,

            0x2C => Key::Letter(b'z'),
            0x2D => Key::Letter(b'x'),
            0x2E => Key::Letter(b'c'),
            0x2F => Key::Letter(b'v'),
            0x30 => Key::Letter(b'b'),
            0x31 => Key::Letter(b'n'),
            0x32 => Key::Letter(b'm'),

            0x33 => Key::Comma,
            0x34 => Key::Period,
            0x35 => Key::Slash,

            0x36 => Key::RightShift,
            0x37 => Key::KeypadMultiply,
            0x38 => Key::LeftAlt,
            0x39 => Key::Space,
            0x3A => Key::CapsLock,

            0x3B..=0x44 => Key::Function(code - 0x3A),

            0x45 => Key::NumLock,
            0x46 => Key::ScrollLock,

            0x47 => Key::KeypadDigit(7),
            0x48 => Key::KeypadDigit(8),
            0x49 => Key::KeypadDigit(9),
            0x4A => Key::KeypadSubtract,
            0x4B => Key::KeypadDigit(4),
            0x4C => Key::KeypadDigit(5),
            0x4D => Key::KeypadDigit(6),
            0x4E => Key::KeypadAdd,
            0x4F => Key::KeypadDigit(1),
            0x50 => Key::KeypadDigit(2),
            0x51 => Key::KeypadDigit(3),
            0x52 => Key::KeypadDigit(0),
            0x53 => Key::KeypadDecimal,

            0x57 => Key::Function(11),
            0x58 => Key::Function(12),

            // 日本語106/109キーボード
            0x70 => Key::Kana,
            0x73 => Key::JisBackslash,
            0x79 => Key::Convert,
            0x7B => Key::NonConvert,
            0x7D => Key::Yen,

            _ => return None,
        }
    };

    Some(KeyEvent {
        key,
        pressed,
    })
}