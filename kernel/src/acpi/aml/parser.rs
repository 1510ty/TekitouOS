const DSDT_HEADER_SIZE: usize = 36;

const OP_NAME: u8 = 0x08;
const OP_PACKAGE: u8 = 0x12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmlError {
    InvalidDsdt,
    S5NotFound,
    InvalidName,
    MissingPackage,
    InvalidPackageLength,
    InvalidPackageContents {
        offset: usize,
        package_end: usize,
    },
    UnsupportedInteger,
    InvalidSleepType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct S5SleepTypes {
    pub pm1a: u8,
    pub pm1b: u8,
}

/// DSDTから _S5_ のPackageを取得する。
///
/// 現段階ではルート名前空間の静的NameOpを対象とする。
/// 完全なAMLインタプリタではない。
pub fn parse_s5(dsdt: &[u8]) -> Result<S5SleepTypes, AmlError> {
    if dsdt.len() < DSDT_HEADER_SIZE
        || &dsdt[0..4] != b"DSDT"
    {
        return Err(AmlError::InvalidDsdt);
    }

    let aml = &dsdt[DSDT_HEADER_SIZE..];

    for i in 0..aml.len() {
        if aml[i] != OP_NAME {
            continue;
        }

        let mut name_offset = i + 1;

        // ルート名前空間を明示するRootChar。
        if aml.get(name_offset) == Some(&0x5C) {
            name_offset += 1;
        }

        let name_end = match name_offset.checked_add(4) {
            Some(end) => end,
            None => continue,
        };

        if aml.get(name_offset..name_end) != Some(&b"_S5_"[..]) {
            continue;
        }

        let package_offset = name_end;

        if aml.get(package_offset) != Some(&OP_PACKAGE) {
            continue;
        }

        return parse_package(aml, package_offset);
    }

    Err(AmlError::S5NotFound)
}

/// _S5_ のPackageから最初の2つのSleep Typeを取得する。
fn parse_package(
    aml: &[u8],
    package_offset: usize,
) -> Result<S5SleepTypes, AmlError> {
    // PackageOpの次がPkgLength。
    let length_offset = package_offset + 1;

    let (package_length, encoded_length_size) =
        read_package_length(aml, length_offset)?;

    if package_length < encoded_length_size + 1 {
        return Err(AmlError::InvalidPackageLength);
    }

    // PkgLengthは自身の先頭からPackage末尾までの長さ。
    let package_end = length_offset
        .checked_add(package_length)
        .ok_or(AmlError::InvalidPackageLength)?;

    if package_end > aml.len() {
        return Err(AmlError::InvalidPackageLength);
    }

    let mut cursor = length_offset
        .checked_add(encoded_length_size)
        .ok_or(AmlError::InvalidPackageLength)?;

    // NumElements
    let element_count = *aml
        .get(cursor)
        .filter(|_| cursor < package_end)
        .ok_or(AmlError::InvalidPackageContents {
            offset: cursor,
            package_end,
        })?;

    cursor += 1;

    if element_count < 2 {
        return Err(AmlError::InvalidPackageContents {
            offset: cursor - 1,
            package_end,
        });
    }

    // SLP_TYPa
    let pm1a = read_integer(aml, &mut cursor, package_end)?;

    // SLP_TYPb
    let pm1b = read_integer(aml, &mut cursor, package_end)?;

    // SLP_TYPは3bitなので0～7のみ有効。
    if pm1a > 7 || pm1b > 7 {
        return Err(AmlError::InvalidSleepType);
    }

    Ok(S5SleepTypes {
        pm1a: pm1a as u8,
        pm1b: pm1b as u8,
    })
}

/// AMLのPkgLengthをデコードする。
///
/// 戻り値:
/// (パッケージ全体の長さ, PkgLength自体のバイト数)
fn read_package_length(
    aml: &[u8],
    offset: usize,
) -> Result<(usize, usize), AmlError> {
    let lead = *aml
        .get(offset)
        .ok_or(AmlError::InvalidPackageLength)?;

    let follow_bytes = (lead >> 6) as usize;

    if follow_bytes == 0 {
        return Ok((
            (lead & 0x3F) as usize,
            1,
        ));
    }

    // 複数バイト形式ではbit 4～5は予約。
    if lead & 0x30 != 0 {
        return Err(AmlError::InvalidPackageLength);
    }

    let mut length = (lead & 0x0F) as usize;

    for i in 0..follow_bytes {
        let byte_offset = offset
            .checked_add(1 + i)
            .ok_or(AmlError::InvalidPackageLength)?;

        let byte = *aml
            .get(byte_offset)
            .ok_or(AmlError::InvalidPackageLength)?;

        length |= (byte as usize) << (4 + i * 8);
    }

    Ok((
        length,
        1 + follow_bytes,
    ))
}

/// AMLの整数オブジェクトを読み込む。
fn read_integer(
    aml: &[u8],
    cursor: &mut usize,
    end: usize,
) -> Result<u64, AmlError> {
    let opcode = read_byte(aml, cursor, end)?;

    match opcode {
        // ZeroOp
        0x00 => Ok(0),

        // OneOp
        0x01 => Ok(1),

        // OnesOp
        0xFF => Ok(u64::MAX),

        // BytePrefix
        0x0A => {
            Ok(read_unsigned(aml, cursor, end, 1)?)
        }

        // WordPrefix
        0x0B => {
            Ok(read_unsigned(aml, cursor, end, 2)?)
        }

        // DWordPrefix
        0x0C => {
            Ok(read_unsigned(aml, cursor, end, 4)?)
        }

        // QWordPrefix
        0x0E => {
            read_unsigned(aml, cursor, end, 8)
        }

        _ => Err(AmlError::UnsupportedInteger),
    }
}

fn read_unsigned(
    aml: &[u8],
    cursor: &mut usize,
    end: usize,
    size: usize,
) -> Result<u64, AmlError> {
    let start = *cursor;

    let next = (*cursor)
        .checked_add(size)
        .ok_or(AmlError::InvalidPackageContents {
            offset: start,
            package_end: end,
        })?;

    if next > end || next > aml.len() {
        return Err(AmlError::InvalidPackageContents {
            offset: start,
            package_end: end,
        });
    }

    let mut value = 0u64;

    for i in 0..size {
        value |= (aml[*cursor + i] as u64) << (i * 8);
    }

    *cursor = next;

    Ok(value)
}

fn read_byte(
    aml: &[u8],
    cursor: &mut usize,
    end: usize,
) -> Result<u8, AmlError> {
    if *cursor >= end || *cursor >= aml.len() {
        return Err(AmlError::InvalidPackageContents {
            offset: *cursor,
            package_end: end,
        });
    }

    let value = aml[*cursor];

    *cursor += 1;

    Ok(value)
}