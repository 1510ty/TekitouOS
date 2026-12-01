
/// 4段ページングで使用する仮想アドレスのインデックス。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageIndices {
    pub pml4: usize,
    pub pdpt: usize,
    pub pd: usize,
    pub pt: usize,
    pub offset: usize,
}

/// 48bit仮想アドレスを4段階のインデックスに分解する。
///
/// 非CanonicalなアドレスはNoneを返す。
pub fn split_virtual_address(address: u64) -> Option<PageIndices> {
    let upper = address >> 48;
    let sign_bit = (address >> 47) & 1;

    // 48bit Canonical Addressを検証する。
    if (sign_bit == 0 && upper != 0)
        || (sign_bit == 1 && upper != 0xFFFF)
    {
        return None;
    }

    Some(PageIndices {
        pml4: ((address >> 39) & 0x1FF) as usize,
        pdpt: ((address >> 30) & 0x1FF) as usize,
        pd:   ((address >> 21) & 0x1FF) as usize,
        pt:   ((address >> 12) & 0x1FF) as usize,
        offset: (address & 0xFFF) as usize,
    })
}
