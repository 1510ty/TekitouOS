use super::rsdp;

const HEADER_SIZE: usize = 36;
const MAX_TABLE_SIZE: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub enum SdtError {
    NullAddress,
    AddressOverflow,
    TooSmall,
    TooLarge,
    InvalidChecksum,
    InvalidRootSignature,
    InvalidEntryLength,
}

#[derive(Clone, Copy)]
pub struct Sdt {
    data: &'static [u8],
}

impl Sdt {
    /// 物理アドレスからACPIテーブルを取得する。
    ///
    /// # Safety
    /// addressからテーブル全体が現在の
    /// アドレス空間にマッピングされている必要がある。
    pub unsafe fn from_physical(
        address: u64,
    ) -> Result<Self, SdtError> {
        if address == 0 {
            return Err(SdtError::NullAddress);
        }

        if address.checked_add(HEADER_SIZE as u64).is_none() {
            return Err(SdtError::AddressOverflow);
        }

        let header = unsafe {
            core::slice::from_raw_parts(
                address as *const u8,
                HEADER_SIZE,
            )
        };

        let length = read_u32(header, 4) as usize;

        if length < HEADER_SIZE {
            return Err(SdtError::TooSmall);
        }

        if length > MAX_TABLE_SIZE {
            return Err(SdtError::TooLarge);
        }

        if address.checked_add(length as u64).is_none() {
            return Err(SdtError::AddressOverflow);
        }

        let data = unsafe {
            core::slice::from_raw_parts(
                address as *const u8,
                length,
            )
        };

        if !checksum_valid(data) {
            return Err(SdtError::InvalidChecksum);
        }

        Ok(Self { data })
    }

    pub fn signature(&self) -> &[u8; 4] {
        self.data[0..4]
            .try_into()
            .unwrap()
    }

    pub fn length(&self) -> usize {
        self.data.len()
    }

    pub fn data(&self) -> &'static [u8] {
        self.data
    }

    /// XSDT/RSDTから指定したテーブルを検索する。
    ///
    /// # Safety
    /// 子テーブルの物理アドレスがマッピングされている必要がある。
    pub unsafe fn find_table(
        &self,
        signature: &[u8; 4],
    ) -> Result<Option<Sdt>, SdtError> {
        let root = self.signature();

        let entry_size = match root {
            b"XSDT" => 8,
            b"RSDT" => 4,
            _ => return Err(SdtError::InvalidRootSignature),
        };

        let entries = &self.data[HEADER_SIZE..];

        if entries.len() % entry_size != 0 {
            return Err(SdtError::InvalidEntryLength);
        }

        for entry in entries.chunks_exact(entry_size) {
            let address = if entry_size == 8 {
                read_u64(entry, 0)
            } else {
                read_u32(entry, 0) as u64
            };

            if address == 0 {
                continue;
            }

            let table = unsafe {
                Sdt::from_physical(address)?
            };

            if table.signature() == signature {
                return Ok(Some(table));
            }
        }

        Ok(None)
    }
}

fn read_u32(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ])
}

fn read_u64(data: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
        data[offset + 4],
        data[offset + 5],
        data[offset + 6],
        data[offset + 7],
    ])
}

fn checksum_valid(data: &[u8]) -> bool {
    data.iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte))
        == 0
}