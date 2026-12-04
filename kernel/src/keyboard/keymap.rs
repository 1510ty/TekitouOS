use super::scancode::{Key, KeyEvent};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImeKey {
    HalfWidth,
    Kana,
    Convert,
    NonConvert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    Character(char),

    Enter,
    Backspace,
    Tab,
    Escape,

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

    Function(u8),

    Ime(ImeKey),

    PrintScreen,
    Pause,
    Break,
}

pub struct KeyMap {
    left_shift: bool,
    right_shift: bool,

    left_ctrl: bool,
    right_ctrl: bool,

    caps_lock: bool,
    num_lock: bool,
    scroll_lock: bool,

    caps_down: bool,
    num_down: bool,
    scroll_down: bool,
}

impl KeyMap {
    pub const fn new() -> Self {
        Self {
            left_shift: false,
            right_shift: false,

            left_ctrl: false,
            right_ctrl: false,

            caps_lock: false,
            num_lock: false,
            scroll_lock: false,

            caps_down: false,
            num_down: false,
            scroll_down: false,
        }
    }

    /// キーイベントを文字・操作イベントへ変換する。
    pub fn process(
        &mut self,
        event: KeyEvent,
    ) -> Option<InputEvent> {
        let key = event.key;
        let pressed = event.pressed;

        // 修飾キーの状態を更新する。
        match key {
            Key::LeftShift => {
                self.left_shift = pressed;
                return None;
            }

            Key::RightShift => {
                self.right_shift = pressed;
                return None;
            }

            Key::LeftCtrl => {
                self.left_ctrl = pressed;
                return None;
            }

            Key::RightCtrl => {
                self.right_ctrl = pressed;
                return None;
            }

            Key::CapsLock => {
                if pressed && !self.caps_down {
                    self.caps_lock = !self.caps_lock;
                }

                self.caps_down = pressed;
                return None;
            }

            Key::NumLock => {
                if pressed && !self.num_down {
                    self.num_lock = !self.num_lock;
                }

                self.num_down = pressed;
                return None;
            }

            Key::ScrollLock => {
                if pressed && !self.scroll_down {
                    self.scroll_lock = !self.scroll_lock;
                }

                self.scroll_down = pressed;
                return None;
            }

            // Altは現段階では文字変換に使用しない。
            Key::LeftAlt | Key::RightAlt
            | Key::LeftGui | Key::RightGui
            | Key::Menu => {
                return None;
            }

            _ => {}
        }

        // 解放イベントでは文字を出力しない。
        if !pressed {
            return None;
        }

        let shift = self.left_shift || self.right_shift;
        let ctrl = self.left_ctrl || self.right_ctrl;

        match key {
            Key::Letter(letter) => {
                if ctrl {
                    let code = letter.to_ascii_lowercase();

                    if code.is_ascii_lowercase() {
                        return Some(InputEvent::Character(
                            (code - b'a' + 1) as char
                        ));
                    }

                    return None;
                }

                let uppercase = self.caps_lock ^ shift;

                let character = if uppercase {
                    letter.to_ascii_uppercase()
                } else {
                    letter.to_ascii_lowercase()
                };

                Some(InputEvent::Character(
                    character as char
                ))
            }

            Key::Digit(digit) => {
                let normal = match digit {
                    0..=9 => b'0' + digit,
                    _ => return None,
                };

                let shifted = match digit {
                    1 => b'!',
                    2 => b'"',
                    3 => b'#',
                    4 => b'$',
                    5 => b'%',
                    6 => b'&',
                    7 => b'\'',
                    8 => b'(',
                    9 => b')',
                    0 => b'0',
                    _ => return None,
                };

                let selected = if shift {
                    shifted
                } else {
                    normal
                };

                Some(InputEvent::Character(selected as char))
            }

            // JIS配列の記号。
            Key::Minus => {
                character('-', '=', shift)
            }

            Key::Caret => {
                character('^', '~', shift)
            }

            Key::Yen => {
                character('\\', '|', shift)
            }

            Key::At => {
                character('@', '`', shift)
            }

            Key::LeftBracket => {
                character('[', '{', shift)
            }

            Key::RightBracket => {
                character(']', '}', shift)
            }

            Key::Semicolon => {
                character(';', '+', shift)
            }

            Key::Colon => {
                character(':', '*', shift)
            }

            Key::JisBackslash => {
                character('\\', '_', shift)
            }

            Key::Comma => {
                character(',', '<', shift)
            }

            Key::Period => {
                character('.', '>', shift)
            }

            Key::Slash => {
                character('/', '?', shift)
            }

            Key::Space => {
                Some(InputEvent::Character(' '))
            }

            Key::Enter => {
                Some(InputEvent::Enter)
            }

            Key::Backspace => {
                Some(InputEvent::Backspace)
            }

            Key::Tab => {
                Some(InputEvent::Tab)
            }

            Key::Escape => {
                Some(InputEvent::Escape)
            }

            Key::Function(number) => {
                Some(InputEvent::Function(number))
            }

            Key::Kana => {
                Some(InputEvent::Ime(ImeKey::Kana))
            }

            Key::HalfWidth => {
                Some(InputEvent::Ime(ImeKey::HalfWidth))
            }

            Key::Convert => {
                Some(InputEvent::Ime(ImeKey::Convert))
            }

            Key::NonConvert => {
                Some(InputEvent::Ime(ImeKey::NonConvert))
            }

            Key::ArrowUp => Some(InputEvent::ArrowUp),
            Key::ArrowDown => Some(InputEvent::ArrowDown),
            Key::ArrowLeft => Some(InputEvent::ArrowLeft),
            Key::ArrowRight => Some(InputEvent::ArrowRight),

            Key::Home => Some(InputEvent::Home),
            Key::End => Some(InputEvent::End),
            Key::PageUp => Some(InputEvent::PageUp),
            Key::PageDown => Some(InputEvent::PageDown),
            Key::Insert => Some(InputEvent::Insert),
            Key::Delete => Some(InputEvent::Delete),

            Key::PrintScreen => {
                Some(InputEvent::PrintScreen)
            }

            Key::Pause => {
                Some(InputEvent::Pause)
            }

            Key::Break => {
                Some(InputEvent::Break)
            }

            Key::KeypadDigit(digit) => {
                self.keypad_digit(digit, shift)
            }

            Key::KeypadDecimal => {
                if self.num_lock ^ shift {
                    Some(InputEvent::Character('.'))
                } else {
                    Some(InputEvent::Delete)
                }
            }

            Key::KeypadAdd => {
                character('+', '+', false)
            }

            Key::KeypadSubtract => {
                character('-', '-', false)
            }

            Key::KeypadMultiply => {
                character('*', '*', false)
            }

            Key::KeypadDivide => {
                character('/', '/', false)
            }

            _ => None,
        }
    }

    fn keypad_digit(
        &self,
        digit: u8,
        shift: bool,
    ) -> Option<InputEvent> {
        let numeric = self.num_lock ^ shift;

        if numeric {
            if digit <= 9 {
                return Some(InputEvent::Character(
                    (b'0' + digit) as char
                ));
            }

            return None;
        }

        match digit {
            0 => Some(InputEvent::Insert),
            1 => Some(InputEvent::End),
            2 => Some(InputEvent::ArrowDown),
            3 => Some(InputEvent::PageDown),
            4 => Some(InputEvent::ArrowLeft),
            5 => None,
            6 => Some(InputEvent::ArrowRight),
            7 => Some(InputEvent::Home),
            8 => Some(InputEvent::ArrowUp),
            9 => Some(InputEvent::PageUp),
            _ => None,
        }
    }

    pub fn is_caps_lock(&self) -> bool {
        self.caps_lock
    }

    pub fn is_num_lock(&self) -> bool {
        self.num_lock
    }

    pub fn is_scroll_lock(&self) -> bool {
        self.scroll_lock
    }
}

fn character(
    normal: char,
    shifted: char,
    shift: bool,
) -> Option<InputEvent> {
    let selected = if shift {
        shifted
    } else {
        normal
    };

    Some(InputEvent::Character(selected))
}