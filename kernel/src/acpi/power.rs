use core::arch::asm;
use core::hint::spin_loop;
use core::sync::atomic::Ordering;
use crate::acpi::fadt::GenericAddress;
use super::{
    fadt_info,
    s5_sleep_types,
};

const SCI_EN: u16 = 1 << 0;

const SLP_TYP_SHIFT: u32 = 10;
const SLP_TYP_MASK: u16 = 0b111 << SLP_TYP_SHIFT;

const SLP_EN: u16 = 1 << 13;

const ACPI_ENABLE_TIMEOUT_TICKS: u64 = 300;
const ACPI_ENABLE_MAX_POLLS: usize = 100_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerError {
    AcpiNotInitialized,
    S5NotAvailable,

    HardwareReducedUnsupported,

    MissingPm1a,
    InvalidPm1ControlLength,
    InvalidPm1Gas,

    UnsupportedAddressSpace(u8),
    UnsupportedAccessSize(u8),

    PortOutOfRange,

    AcpiModeCannotBeEnabled,
    AcpiModeEnableTimeout,
    AcpiModeNotEnabled,

    InvalidSleepType,
}

/// PM1 Control RegisterのSystem I/Oポートを検証する。
///
/// 現在は16bitのSystem I/Oアクセスのみ対応。
fn validate_pm1_port(
    gas: GenericAddress,
    register_length: u8,
) -> Result<u16, PowerError> {
    if !gas.is_system_io() {
        return Err(
            PowerError::UnsupportedAddressSpace(
                gas.address_space_id
            )
        );
    }

    if register_length < 2
        || gas.register_bit_offset != 0
        || gas.register_bit_width < 16
    {
        return Err(PowerError::InvalidPm1Gas);
    }

    // GAS AccessSize:
    // 0 = Undefined
    // 1 = Byte
    // 2 = Word
    // 3 = DWord
    // 4 = QWord
    //
    // Widthが16bitなので、Undefinedの場合もWordアクセスを使用。
    if gas.access_size != 0 && gas.access_size != 2 {
        return Err(
            PowerError::UnsupportedAccessSize(
                gas.access_size
            )
        );
    }

    // 16bitポートアクセスなので、最後のポートを超えないこと。
    if gas.address > (u16::MAX - 1) as u64 {
        return Err(PowerError::PortOutOfRange);
    }

    Ok(gas.address as u16)
}

#[inline(always)]
unsafe fn inb(port: u16) -> u8 {
    let value: u8;

    unsafe {
        asm!(
        "in al, dx",
        in("dx") port,
        out("al") value,
        options(nomem, nostack, preserves_flags)
        );
    }

    value
}

#[inline(always)]
unsafe fn outb(port: u16, value: u8) {
    unsafe {
        asm!(
        "out dx, al",
        in("dx") port,
        in("al") value,
        options(nomem, nostack, preserves_flags)
        );
    }
}

#[inline(always)]
unsafe fn inw(port: u16) -> u16 {
    let value: u16;

    unsafe {
        asm!(
        "in ax, dx",
        in("dx") port,
        out("ax") value,
        options(nomem, nostack, preserves_flags)
        );
    }

    value
}

#[inline(always)]
unsafe fn outw(port: u16, value: u16) {
    unsafe {
        asm!(
        "out dx, ax",
        in("dx") port,
        in("ax") value,
        options(nomem, nostack, preserves_flags)
        );
    }
}

/// PM1 Control Registerを読む。
#[inline]
fn read_pm1(port: u16) -> u16 {
    unsafe {
        inw(port)
    }
}

/// PM1 Control Registerに書き込む。
#[inline]
fn write_pm1(port: u16, value: u16) {
    unsafe {
        outw(port, value)
    }
}

/// ACPIモードが有効か確認する。
pub fn is_acpi_mode_enabled() -> Result<bool, PowerError> {
    let fadt = fadt_info()
        .ok_or(PowerError::AcpiNotInitialized)?;

    if fadt.hardware_reduced {
        return Err(PowerError::HardwareReducedUnsupported);
    }

    let pm1a = fadt.pm1a_control
        .ok_or(PowerError::MissingPm1a)?;

    let port = validate_pm1_port(
        pm1a,
        fadt.pm1_control_length,
    )?;

    Ok(read_pm1(port) & SCI_EN != 0)
}

/// ACPIモードを有効化する。
fn enable_acpi_mode(
    fadt: &super::Fadt,
    pm1a_port: u16,
) -> Result<(), PowerError> {
    // すでにACPIモードなら何もしない。
    if read_pm1(pm1a_port) & SCI_EN != 0 {
        return Ok(());
    }

    // ACPI_ENABLEが0なら、LegacyからACPIへの
    // 切り替えコマンドは利用できない。
    if fadt.smi_command_port == 0
        || fadt.acpi_enable == 0
    {
        return Err(
            PowerError::AcpiModeCannotBeEnabled
        );
    }

    if fadt.smi_command_port > u16::MAX as u32 {
        return Err(PowerError::PortOutOfRange);
    }

    let smi_port = fadt.smi_command_port as u16;

    // SMI Command PortへACPI_ENABLEを送信。
    unsafe {
        outb(smi_port, fadt.acpi_enable);
    }

    crate::println!(
        "[ACPI] Sent ACPI_ENABLE to {:#06x}",
        smi_port
    );

    // SCI_ENがセットされるまで待つ。
    // 現在のPITは100Hzなので最大3秒。
    let start_tick =
        crate::idt::TICKS.load(Ordering::Relaxed);

    for _ in 0..ACPI_ENABLE_MAX_POLLS {
        let current = read_pm1(pm1a_port);

        if current & SCI_EN != 0 {
            crate::println!(
                "[ACPI] ACPI mode enabled!"
            );

            return Ok(());
        }

        let current_tick =
            crate::idt::TICKS.load(Ordering::Relaxed);

        if current_tick.wrapping_sub(start_tick)
            >= ACPI_ENABLE_TIMEOUT_TICKS
        {
            return Err(
                PowerError::AcpiModeEnableTimeout
            );
        }

        spin_loop();
    }

    Err(PowerError::AcpiModeEnableTimeout)
}

/// S5へ移行するためのPM1 Control値を生成する。
fn make_s5_control_value(
    current: u16,
    sleep_type: u8,
) -> Result<u16, PowerError> {
    if sleep_type > 7 {
        return Err(PowerError::InvalidSleepType);
    }

    // 現在の制御値を維持しながら、
    // SLP_TYPとSLP_ENだけを更新する。
    let value = current
        & !(SLP_TYP_MASK | SLP_EN);

    let value = value
        | ((sleep_type as u16) << SLP_TYP_SHIFT)
        | SLP_EN;

    Ok(value)
}

/// ACPI S5 (Soft Off) を要求する。
///
/// エラー時は呼び出し元へ戻る。
/// SLP_ENを書き込んだ後は、通常はハードウェアが
/// 電源を切る。電源断されなかった場合に備えてCPUを停止する。
///
/// 現段階ではAMLの _PTS(5) は実行しない。
pub fn poweroff() -> Result<(), PowerError> {
    let fadt = fadt_info()
        .ok_or(PowerError::AcpiNotInitialized)?;

    let s5 = s5_sleep_types()
        .ok_or(PowerError::S5NotAvailable)?;

    if fadt.hardware_reduced {
        return Err(PowerError::HardwareReducedUnsupported);
    }

    if fadt.pm1_control_length < 2 {
        return Err(PowerError::InvalidPm1ControlLength);
    }

    // ---- PM1a ----

    let pm1a_gas = fadt.pm1a_control
        .ok_or(PowerError::MissingPm1a)?;

    let pm1a_port = validate_pm1_port(
        pm1a_gas,
        fadt.pm1_control_length,
    )?;

    // ---- PM1b ----

    let pm1b_port = fadt.pm1b_control
        .map(|gas| {
            validate_pm1_port(
                gas,
                fadt.pm1_control_length,
            )
        })
        .transpose()?;

    // ---- ACPI Mode ----

    enable_acpi_mode(&fadt, pm1a_port)?;

    if read_pm1(pm1a_port) & SCI_EN == 0 {
        return Err(PowerError::AcpiModeNotEnabled);
    }

    // ---- S5 Control Values ----

    let current_a = read_pm1(pm1a_port);

    let value_a = make_s5_control_value(
        current_a,
        s5.pm1a,
    )?;

    let value_b = match pm1b_port {
        Some(port) => {
            let current_b = read_pm1(port);

            Some((
                port,
                make_s5_control_value(
                    current_b,
                    s5.pm1b,
                )?,
            ))
        }

        None => None,
    };

    crate::println!(
        "[ACPI] Entering S5..."
    );

    crate::println!(
        "[ACPI] PM1a value: {:#06x}",
        value_a
    );

    if let Some((_, value)) = value_b {
        crate::println!(
            "[ACPI] PM1b value: {:#06x}",
            value
        );
    }

    // ---- Enter S5 ----

    // 以降は割り込みを停止する。
    unsafe {
        asm!(
        "cli",
        options(nomem, nostack)
        );
    }

    // ACPI仕様のS5遷移。
    write_pm1(pm1a_port, value_a);

    if let Some((port, value)) = value_b {
        write_pm1(port, value);
    }

    // 電源断されなかった場合もカーネルを停止させる。
    loop {
        unsafe {
            asm!(
            "hlt",
            options(nomem, nostack)
            );
        }
    }
}