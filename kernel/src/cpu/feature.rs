use super::{cpuid, msr};

const IA32_EFER: u32 = 0xC000_0080;
const EFER_NXE: u64 = 1 << 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NxeError {
    NxNotSupported,
    EnableFailed,
}

/// NXEを有効化する。
pub fn enable_nxe() -> Result<(), NxeError> {
    // CPUがNXをサポートしているか確認する。
    if !cpuid::supports_nx() {
        return Err(NxeError::NxNotSupported);
    }

    // 現在のEFERを取得する。
    let mut efer = unsafe {
        msr::read(IA32_EFER)
    };

    // すでに有効なら何もしない。
    if efer & EFER_NXE != 0 {
        return Ok(());
    }

    // NXE bitをセットする。
    efer |= EFER_NXE;

    unsafe {
        msr::write(IA32_EFER, efer);
    }

    // 書き込み後の値を確認する。
    let verified = unsafe {
        msr::read(IA32_EFER)
    };

    if verified & EFER_NXE == 0 {
        return Err(NxeError::EnableFailed);
    }

    Ok(())
}