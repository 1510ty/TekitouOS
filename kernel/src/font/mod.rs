use core::char;

const MAGIC: &[u8; 8] = b"TEKIFNT1";

const VERSION: u16 = 1;
const FONT_HEIGHT: u16 = 16;

const HEADER_SIZE: usize = 16;
const RECORD_SIZE: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontError {
    TooSmall,
    InvalidMagic,
    UnsupportedVersion,
    UnsupportedHeight,
    InvalidLength,
    InvalidGlyphWidth,
    InvalidCodepoint,
    UnsortedCodepoints,
}

#[derive(Clone, Copy)]
pub struct Glyph {
    pub width: u8,
    pub bitmap: [u16; 16],
}

#[derive(Clone, Copy)]
pub struct Font<'a> {
    data: &'a [u8],
    glyph_count: usize,
}

impl<'a> Font<'a> {
    /// バイト列からフォントを読み込む。
    pub fn from_bytes(data: &'a [u8]) -> Result<Self, FontError> {
        if data.len() < HEADER_SIZE {
            return Err(FontError::TooSmall);
        }

        if &data[0..8] != MAGIC {
            return Err(FontError::InvalidMagic);
        }

        let version = read_u16(data, 8);
        let height = read_u16(data, 10);
        let count = read_u32(data, 12) as usize;

        if version != VERSION {
            return Err(FontError::UnsupportedVersion);
        }

        if height != FONT_HEIGHT {
            return Err(FontError::UnsupportedHeight);
        }

        let expected_size = count
            .checked_mul(RECORD_SIZE)
            .and_then(|v| v.checked_add(HEADER_SIZE))
            .ok_or(FontError::InvalidLength)?;

        if data.len() != expected_size {
            return Err(FontError::InvalidLength);
        }

        // 二分探索できるよう、コードポイントの順序を検証する。
        let mut previous = None;

        for i in 0..count {
            let offset = HEADER_SIZE + i * RECORD_SIZE;

            let codepoint = read_u32(data, offset);
            let width = data[offset + 4];

            if width != 8 && width != 16 {
                return Err(FontError::InvalidGlyphWidth);
            }

            if char::from_u32(codepoint).is_none() {
                return Err(FontError::InvalidCodepoint);
            }

            if let Some(prev) = previous {
                if codepoint <= prev {
                    return Err(FontError::UnsortedCodepoints);
                }
            }

            previous = Some(codepoint);
        }

        Ok(Self {
            data,
            glyph_count: count,
        })
    }

    /// Unicodeコードポイントからグリフを取得する。
    pub fn get_glyph(&self, codepoint: u32) -> Option<Glyph> {
        let mut low = 0;
        let mut high = self.glyph_count;

        while low < high {
            let mid = low + (high - low) / 2;

            let offset = HEADER_SIZE + mid * RECORD_SIZE;
            let current = read_u32(self.data, offset);

            if current < codepoint {
                low = mid + 1;
            } else {
                high = mid;
            }
        }

        if low >= self.glyph_count {
            return None;
        }

        let offset = HEADER_SIZE + low * RECORD_SIZE;

        if read_u32(self.data, offset) != codepoint {
            return None;
        }

        let width = self.data[offset + 4];

        let mut bitmap = [0u16; 16];

        for (i, row) in bitmap.iter_mut().enumerate() {
            let pos = offset + 8 + i * 2;

            *row = read_u16(self.data, pos);
        }

        Some(Glyph {
            width,
            bitmap,
        })
    }

    pub fn glyph_count(&self) -> usize {
        self.glyph_count
    }
}

fn read_u16(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([
        data[offset],
        data[offset + 1],
    ])
}

fn read_u32(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

static FONT_DATA: &[u8] =
    include_bytes!("../../assets/fonts/shinonome16.tkf");

pub fn load_builtin() -> Result<Font<'static>, FontError> {
    Font::from_bytes(FONT_DATA)
}