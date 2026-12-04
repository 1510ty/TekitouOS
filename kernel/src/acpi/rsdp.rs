#[derive(Debug, Clone, Copy)]
pub enum RsdpError {
    NullAddress,
    AddressOverflow,
    InvalidSignature,
    InvalidChecksum,
    InvalidLength,
    MissingRootTable,
}

#[derive(Debug, Clone, Copy)]
pub struct Rsdp {
    pub revision: u8,
    pub rsdt_address: u32,
    pub xsdt_address: u64,
}

const SIGNATURE: &[u8; 8] = b"RSD PTR ";

const BASE_SIZE: usize = 20;
const EXTENDED_SIZE: usize = 36;
const MAX_RSDP_SIZE: usize = 4096;

/// 物理アドレスからRSDPを読み込む。
///
/// # Safety
/// addressからRSDP全体が現在のアドレス空間に
/// マッピングされている必要がある。
pub unsafe fn read(address: u64) -> Result<Rsdp, RsdpError> {
    if address == 0 {
        return Err(RsdpError::NullAddress);
    }

    if address.checked_add(MAX_RSDP_SIZE as u64).is_none() {
        return Err(RsdpError::AddressOverflow);
    }

    let mut signature = [0u8; 8];

    for (i, byte) in signature.iter_mut().enumerate() {
        *byte = unsafe {
            read_byte(address, i)?
        };
    }

    if &signature != SIGNATURE {
        return Err(RsdpError::InvalidSignature);
    }

    if !unsafe { checksum_valid(address, BASE_SIZE)? } {
        return Err(RsdpError::InvalidChecksum);
    }

    let revision = unsafe {
        read_byte(address, 15)?
    };

    let rsdt_address = unsafe {
        read_u32(address, 16)?
    };

    let xsdt_address = if revision >= 2 {
        let length = unsafe {
            read_u32(address, 20)? as usize
        };

        if !(EXTENDED_SIZE..=MAX_RSDP_SIZE).contains(&length) {
            return Err(RsdpError::InvalidLength);
        }

        if address.checked_add(length as u64).is_none() {
            return Err(RsdpError::AddressOverflow);
        }

        if !unsafe { checksum_valid(address, length)? } {
            return Err(RsdpError::InvalidChecksum);
        }

        unsafe {
            read_u64(address, 24)?
        }
    } else {
        0
    };

    if rsdt_address == 0 && xsdt_address == 0 {
        return Err(RsdpError::MissingRootTable);
    }

    Ok(Rsdp {
        revision,
        rsdt_address,
        xsdt_address,
    })
}

unsafe fn read_byte(
    address: u64,
    offset: usize,
) -> Result<u8, RsdpError> {
    let address = address
        .checked_add(offset as u64)
        .ok_or(RsdpError::AddressOverflow)?;

    Ok(unsafe {
        (address as *const u8).read_volatile()
    })
}

unsafe fn read_u32(
    address: u64,
    offset: usize,
) -> Result<u32, RsdpError> {
    let mut bytes = [0u8; 4];

    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = unsafe {
            read_byte(address, offset + i)?
        };
    }

    Ok(u32::from_le_bytes(bytes))
}

unsafe fn read_u64(
    address: u64,
    offset: usize,
) -> Result<u64, RsdpError> {
    let mut bytes = [0u8; 8];

    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = unsafe {
            read_byte(address, offset + i)?
        };
    }

    Ok(u64::from_le_bytes(bytes))
}

unsafe fn checksum_valid(
    address: u64,
    length: usize,
) -> Result<bool, RsdpError> {
    let mut sum = 0u8;

    for i in 0..length {
        sum = sum.wrapping_add(unsafe {
            read_byte(address, i)?
        });
    }

    Ok(sum == 0)
}