use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicBool, Ordering};
use crate::acpi::fadt::Fadt;

mod rsdp;
mod sdt;
mod fadt;
mod aml;
mod power;

pub use aml::S5SleepTypes;
use crate::acpi::power::PowerError;

#[derive(Debug, Clone, Copy)]
pub enum AcpiError {
    MissingRsdp,
    Rsdp(rsdp::RsdpError),
    Sdt(sdt::SdtError),
    MissingFadt,
    Fadt(fadt::FadtError),
    Dsdt(sdt::SdtError),
    InvalidDsdtSignature,
    Aml(aml::AmlError),
}

struct FadtStorage(UnsafeCell<MaybeUninit<Fadt>>);

unsafe impl Sync for FadtStorage {}

static FADT_STORAGE: FadtStorage =
    FadtStorage(UnsafeCell::new(MaybeUninit::uninit()));

static FADT_READY: AtomicBool = AtomicBool::new(false);

struct S5Storage(
    UnsafeCell<MaybeUninit<S5SleepTypes>>
);

unsafe impl Sync for S5Storage {}

static S5_STORAGE: S5Storage =
    S5Storage(UnsafeCell::new(MaybeUninit::uninit()));

static S5_READY: AtomicBool =
    AtomicBool::new(false);

/// 取得済みのS5 Sleep Typeを返す。
pub fn s5_sleep_types() -> Option<S5SleepTypes> {
    if !S5_READY.load(Ordering::Acquire) {
        return None;
    }

    unsafe {
        Some(*(*S5_STORAGE.0.get()).assume_init_ref())
    }
}


/// 初期化済みFADT情報を取得する。
pub fn fadt_info() -> Option<Fadt> {
    if !FADT_READY.load(Ordering::Acquire) {
        return None;
    }

    unsafe {
        Some(*(*FADT_STORAGE.0.get()).assume_init_ref())
    }
}

/// ACPIテーブルの基本情報を取得する。
///
/// 現在はRSDP・XSDT/RSDT・FADTの発見まで。
/// 電源制御情報の解析は次の段階で追加する。
pub fn init(rsdp_address: u64) -> Result<(), AcpiError> {
    if rsdp_address == 0 {
        return Err(AcpiError::MissingRsdp);
    }

    let rsdp = unsafe {
        rsdp::read(rsdp_address)
    }
        .map_err(AcpiError::Rsdp)?;

    crate::println!(
        "[ACPI] RSDP revision: {}",
        rsdp.revision
    );

    let (root_address, expected_signature) =
        if rsdp.xsdt_address != 0 {
            (rsdp.xsdt_address, *b"XSDT")
        } else {
            (rsdp.rsdt_address as u64, *b"RSDT")
        };

    let root = unsafe {
        sdt::Sdt::from_physical(root_address)
    }
        .map_err(AcpiError::Sdt)?;

    if root.signature() != &expected_signature {
        return Err(AcpiError::Sdt(
            sdt::SdtError::InvalidRootSignature
        ));
    }

    crate::println!(
        "[ACPI] Root table: {}",
        core::str::from_utf8(root.signature())
            .unwrap_or("????")
    );

    crate::println!(
        "[ACPI] Root table size: {} bytes",
        root.length()
    );

    let fadt_table = unsafe {
        root.find_table(b"FACP")
    }
        .map_err(AcpiError::Sdt)?
        .ok_or(AcpiError::MissingFadt)?;

    crate::println!(
    "[ACPI] FADT found: {:#x}",
    fadt_table.data().as_ptr() as u64
);

    crate::println!(
    "[ACPI] FADT size: {} bytes",
    fadt_table.length()
);

    // FADT解析
    let parsed_fadt = Fadt::parse(&fadt_table)
        .map_err(AcpiError::Fadt)?;

    // 静的領域に保存
    unsafe {
        (*FADT_STORAGE.0.get()).write(parsed_fadt);
    }

    FADT_READY.store(true, Ordering::Release);

    // ---- DSDT ----

    crate::println!(
    "[ACPI] Loading DSDT: {:#018x}",
    parsed_fadt.dsdt_address
);

    let dsdt = unsafe {
        sdt::Sdt::from_physical(
            parsed_fadt.dsdt_address
        )
    }
        .map_err(AcpiError::Dsdt)?;

    if dsdt.signature() != b"DSDT" {
        return Err(AcpiError::InvalidDsdtSignature);
    }

    crate::println!(
    "[ACPI] DSDT validated! Size: {} bytes",
    dsdt.length()
);

    crate::println!(
    "[ACPI] Parsing AML..."
);

    let sleep_types = aml::parse_s5(dsdt.data())
        .map_err(AcpiError::Aml)?;

    // S5情報を保存。
    unsafe {
        (*S5_STORAGE.0.get()).write(sleep_types);
    }

    S5_READY.store(true, Ordering::Release);

    crate::println!(
    "[ACPI] S5 Sleep Type A: {:#04x}",
    sleep_types.pm1a
);

    crate::println!(
    "[ACPI] S5 Sleep Type B: {:#04x}",
    sleep_types.pm1b
);

    crate::println!(
    "[ACPI] AML parsing completed!"
);

    // 情報表示
    crate::println!(
    "[ACPI] FADT revision: {}.{}",
    parsed_fadt.revision,
    parsed_fadt.minor_version
);

    crate::println!(
    "[ACPI] DSDT: {:#018x}",
    parsed_fadt.dsdt_address
);

    crate::println!(
    "[ACPI] FACS: {:#018x}",
    parsed_fadt.firmware_control_address
);

    crate::println!(
    "[ACPI] Flags: {:#010x}",
    parsed_fadt.flags
);

    crate::println!(
    "[ACPI] Hardware Reduced: {}",
    parsed_fadt.hardware_reduced
);

    crate::println!(
    "[ACPI] Low Power S0 Idle: {}",
    parsed_fadt.low_power_s0_idle_capable
);

    crate::println!(
    "[ACPI] PM1 Control Length: {}",
    parsed_fadt.pm1_control_length
);

    if let Some(gas) = parsed_fadt.pm1a_control {
        crate::println!(
        "[ACPI] PM1a Control: {} addr={:#x} width={} access={}",
        gas.address_space_name(),
        gas.address,
        gas.register_bit_width,
        gas.access_size
    );
    } else {
        crate::println!(
        "[ACPI] PM1a Control: unavailable"
    );
    }

    if let Some(gas) = parsed_fadt.pm1b_control {
        crate::println!(
        "[ACPI] PM1b Control: {} addr={:#x} width={} access={}",
        gas.address_space_name(),
        gas.address,
        gas.register_bit_width,
        gas.access_size
    );
    } else {
        crate::println!(
        "[ACPI] PM1b Control: unavailable"
    );
    }

    if let Some(gas) = parsed_fadt.reset_register {
        crate::println!(
        "[ACPI] Reset Register: {} addr={:#x}",
        gas.address_space_name(),
        gas.address
    );
    }

    if let Some(value) = parsed_fadt.reset_value {
        crate::println!(
        "[ACPI] Reset Value: {:#04x}",
        value
    );
    }

    if let Some(gas) = parsed_fadt.sleep_control_register {
        crate::println!(
        "[ACPI] Sleep Control Register: {} addr={:#x}",
        gas.address_space_name(),
        gas.address
    );
    } else {
        crate::println!(
        "[ACPI] Sleep Control Register: unavailable"
    );
    }

    crate::println!(
    "[ACPI] FADT parsing completed!"
);

    crate::println!(
    "[ACPI] SCI Interrupt: {}",
    parsed_fadt.sci_interrupt
);

    crate::println!(
    "[ACPI] SMI Command: {:#x}",
    parsed_fadt.smi_command_port
);

    crate::println!(
    "[ACPI] ACPI Enable: {:#04x}",
    parsed_fadt.acpi_enable
);

    crate::println!(
    "[ACPI] ACPI Disable: {:#04x}",
    parsed_fadt.acpi_disable
);

    crate::println!(
        "[ACPI] ACPI table discovery completed!"
    );

    Ok(())
}

/// ACPI S5へ移行する。
pub fn poweroff() -> Result<(), PowerError> {
    power::poweroff()
}

/// 現在ACPIモードかどうか確認する。
pub fn is_acpi_mode_enabled() -> Result<bool, PowerError> {
    power::is_acpi_mode_enabled()
}