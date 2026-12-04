use crate::shell::command::CommandResult;
use core::arch::x86_64::__cpuid;

pub fn execute(args: &[&str]) -> CommandResult {
    if !args.is_empty() {
        crate::println!("使い方: sysinfo");
        return CommandResult::Continue;
    }

    crate::println!("TekitouOS システム情報");
    crate::println!("----------------------------");
    crate::println!("アーキテクチャ: x86_64");
    crate::println!("カーネル: TekitouOS");

    print_cpu_info();

    CommandResult::Continue
}

fn print_cpu_info() {
    let leaf0 = unsafe {
        __cpuid(0)
    };

    let mut vendor = [0u8; 12];

    vendor[0..4].copy_from_slice(
        &leaf0.ebx.to_le_bytes()
    );

    vendor[4..8].copy_from_slice(
        &leaf0.edx.to_le_bytes()
    );

    vendor[8..12].copy_from_slice(
        &leaf0.ecx.to_le_bytes()
    );

    let vendor = core::str::from_utf8(&vendor)
        .unwrap_or("Unknown");

    crate::println!("CPU:");
    crate::println!("  ベンダー: {}", vendor);

    if leaf0.eax >= 1 {
        let leaf1 = unsafe {
            __cpuid(1)
        };

        let base_family = (leaf1.eax >> 8) & 0x0F;
        let base_model = (leaf1.eax >> 4) & 0x0F;

        let ext_family = (leaf1.eax >> 20) & 0xFF;
        let ext_model = (leaf1.eax >> 16) & 0x0F;

        let family = if base_family == 0x0F {
            base_family + ext_family
        } else {
            base_family
        };

        let model = if base_family == 0x06
            || base_family == 0x0F
        {
            base_model | (ext_model << 4)
        } else {
            base_model
        };

        let stepping = leaf1.eax & 0x0F;

        crate::println!("  ファミリー: {}", family);
        crate::println!("  モデル: {}", model);
        crate::println!("  ステッピング: {}", stepping);
    }

    print_cpu_brand();
}

fn print_cpu_brand() {
    let max_extended = unsafe {
        __cpuid(0x8000_0000)
    }.eax;

    if max_extended < 0x8000_0004 {
        return;
    }

    let mut brand = [0u8; 48];

    for (index, leaf) in [
        0x8000_0002,
        0x8000_0003,
        0x8000_0004,
    ]
        .iter()
        .enumerate()
    {
        let result = unsafe {
            __cpuid(*leaf)
        };

        let offset = index * 16;

        brand[offset..offset + 4]
            .copy_from_slice(&result.eax.to_le_bytes());

        brand[offset + 4..offset + 8]
            .copy_from_slice(&result.ebx.to_le_bytes());

        brand[offset + 8..offset + 12]
            .copy_from_slice(&result.ecx.to_le_bytes());

        brand[offset + 12..offset + 16]
            .copy_from_slice(&result.edx.to_le_bytes());
    }

    let mut length = brand.len();

    while length > 0
        && (brand[length - 1] == 0
        || brand[length - 1] == b' ')
    {
        length -= 1;
    }

    let name = core::str::from_utf8(
        &brand[..length]
    )
        .unwrap_or("Unknown");

    crate::println!("  Name: {}", name);
}