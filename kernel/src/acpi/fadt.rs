use super::sdt::Sdt;

const MIN_FADT_SIZE: usize = 116;

// FADT offsets
const OFFSET_FIRMWARE_CTRL: usize = 36;
const OFFSET_DSDT: usize = 40;
const OFFSET_PM1A_CNT_BLK: usize = 64;
const OFFSET_PM1B_CNT_BLK: usize = 68;
const OFFSET_PM1_CNT_LEN: usize = 89;
const OFFSET_FLAGS: usize = 112;
const OFFSET_RESET_REG: usize = 116;
const OFFSET_RESET_VALUE: usize = 128;
const OFFSET_FADT_MINOR_VERSION: usize = 131;

const OFFSET_X_FIRMWARE_CTRL: usize = 132;
const OFFSET_X_DSDT: usize = 140;
const OFFSET_X_PM1A_CNT_BLK: usize = 172;
const OFFSET_X_PM1B_CNT_BLK: usize = 184;

const OFFSET_SLEEP_CONTROL_REG: usize = 244;
const OFFSET_SLEEP_STATUS_REG: usize = 256;

const FLAG_HARDWARE_REDUCED_ACPI: u32 = 1 << 20;
const FLAG_LOW_POWER_S0_IDLE_CAPABLE: u32 = 1 << 21;

const ADDRESS_SPACE_SYSTEM_MEMORY: u8 = 0;
const ADDRESS_SPACE_SYSTEM_IO: u8 = 1;

const OFFSET_SCI_INT: usize = 46;
const OFFSET_SMI_CMD: usize = 48;
const OFFSET_ACPI_ENABLE: usize = 52;
const OFFSET_ACPI_DISABLE: usize = 53;

    


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FadtError {
    InvalidSignature,
    TooShort,
    InvalidPm1ControlLength,
    MissingPm1aControl,
    MissingDsdt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenericAddress {
    pub address_space_id: u8,
    pub register_bit_width: u8,
    pub register_bit_offset: u8,
    pub access_size: u8,
    pub address: u64,
}

impl GenericAddress {
    pub fn is_system_memory(&self) -> bool {
        self.address_space_id == ADDRESS_SPACE_SYSTEM_MEMORY
    }

    pub fn is_system_io(&self) -> bool {
        self.address_space_id == ADDRESS_SPACE_SYSTEM_IO
    }

    pub fn is_usable_for_pm1(&self) -> bool {
        self.address != 0
            && (self.is_system_memory() || self.is_system_io())
    }

    pub fn address_space_name(&self) -> &'static str {
        match self.address_space_id {
            ADDRESS_SPACE_SYSTEM_MEMORY => "SystemMemory",
            ADDRESS_SPACE_SYSTEM_IO => "SystemIO",
            _ => "Other",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Fadt {
    /// FADTのRevision
    pub revision: u8,

    /// FADTのMinor Version
    pub minor_version: u8,

    /// Firmware Control Structure (FACS) の物理アドレス
    pub firmware_control_address: u64,

    /// DSDTの物理アドレス
    pub dsdt_address: u64,

    /// PM1 Control Registerの長さ
    pub pm1_control_length: u8,

    /// PM1a Control Register
    pub pm1a_control: Option<GenericAddress>,

    /// PM1b Control Register
    pub pm1b_control: Option<GenericAddress>,

    /// FADT Flags
    pub flags: u32,

    /// Hardware-Reduced ACPIか
    pub hardware_reduced: bool,

    /// Low Power S0 Idleに対応しているか
    pub low_power_s0_idle_capable: bool,

    /// Reset Register
    pub reset_register: Option<GenericAddress>,

    /// Reset Registerに書き込む値
    pub reset_value: Option<u8>,

    /// Hardware-Reduced ACPI用Sleep Control Register
    pub sleep_control_register: Option<GenericAddress>,

    /// Hardware-Reduced ACPI用Sleep Status Register
    pub sleep_status_register: Option<GenericAddress>,

    pub sci_interrupt: u16,

    pub smi_command_port: u32,
    pub acpi_enable: u8,
    pub acpi_disable: u8,
}

impl Fadt {
    /// FADTを解析する。
    pub fn parse(table: &Sdt) -> Result<Self, FadtError> {
        let data = table.data();

        if table.signature() != b"FACP" {
            return Err(FadtError::InvalidSignature);
        }

        if data.len() < MIN_FADT_SIZE {
            return Err(FadtError::TooShort);
        }

        let revision = data[8];

        // ---- DSDT ----

        let legacy_dsdt = read_u32(data, OFFSET_DSDT) as u64;

        // Extended DSDTが存在し、0以外ならそちらを優先。
        let extended_dsdt = read_optional_u64(
            data,
            OFFSET_X_DSDT,
        );

        let dsdt_address = extended_dsdt
            .filter(|&address| address != 0)
            .unwrap_or(legacy_dsdt);

        if dsdt_address == 0 {
            return Err(FadtError::MissingDsdt);
        }

        // ---- Firmware Control Structure ----

        let legacy_facs =
            read_u32(data, OFFSET_FIRMWARE_CTRL) as u64;

        let extended_facs = read_optional_u64(
            data,
            OFFSET_X_FIRMWARE_CTRL,
        );

        let firmware_control_address = extended_facs
            .filter(|&address| address != 0)
            .unwrap_or(legacy_facs);

        // ---- ACPI Mode ----

        let sci_interrupt = read_u16(data, OFFSET_SCI_INT);

        let smi_command_port = read_u32(data, OFFSET_SMI_CMD);

        let acpi_enable = data[OFFSET_ACPI_ENABLE];
        let acpi_disable = data[OFFSET_ACPI_DISABLE];

        // ---- Flags ----

        let flags = read_u32(data, OFFSET_FLAGS);

        let hardware_reduced =
            flags & FLAG_HARDWARE_REDUCED_ACPI != 0;

        let low_power_s0_idle_capable =
            flags & FLAG_LOW_POWER_S0_IDLE_CAPABLE != 0;

        // ---- PM1 Control Register ----

        let pm1_control_length =
            data[OFFSET_PM1_CNT_LEN];

        let (pm1a_control, pm1b_control) =
            if hardware_reduced {
                // Hardware-Reduced ACPIでは
                // 従来のPM1ハードウェアレジスタを使用しない。
                (None, None)
            } else {
                if pm1_control_length < 2 {
                    return Err(
                        FadtError::InvalidPm1ControlLength
                    );
                }

                let pm1a = choose_pm1_control(
                    data,
                    OFFSET_X_PM1A_CNT_BLK,
                    OFFSET_PM1A_CNT_BLK,
                    pm1_control_length,
                );

                let pm1b = choose_pm1_control(
                    data,
                    OFFSET_X_PM1B_CNT_BLK,
                    OFFSET_PM1B_CNT_BLK,
                    pm1_control_length,
                );

                if pm1a.is_none() {
                    return Err(FadtError::MissingPm1aControl);
                }

                (pm1a, pm1b)
            };

        // ---- Reset Register ----

        let reset_register = read_gas(
            data,
            OFFSET_RESET_REG,
        );

        let reset_value = data
            .get(OFFSET_RESET_VALUE)
            .copied();

        // ---- Hardware-Reduced Sleep Registers ----

        let sleep_control_register = read_gas(
            data,
            OFFSET_SLEEP_CONTROL_REG,
        );

        let sleep_status_register = read_gas(
            data,
            OFFSET_SLEEP_STATUS_REG,
        );

        let minor_version = data
            .get(OFFSET_FADT_MINOR_VERSION)
            .copied()
            .unwrap_or(0);

        Ok(Self {
            revision,
            minor_version,

            firmware_control_address,
            dsdt_address,

            pm1_control_length,
            pm1a_control,
            pm1b_control,

            flags,
            hardware_reduced,
            low_power_s0_idle_capable,

            reset_register,
            reset_value,

            sleep_control_register,
            sleep_status_register,

            sci_interrupt,
            smi_command_port,
            acpi_enable,
            acpi_disable,
        })
    }
}

/// Extended GASが利用できる場合はそちらを優先する。
///
/// 使用できなければ従来の32bit System I/Oアドレスを利用する。
fn choose_pm1_control(
    data: &[u8],
    extended_offset: usize,
    legacy_offset: usize,
    register_length: u8,
) -> Option<GenericAddress> {
    if let Some(gas) = read_gas(data, extended_offset) {
        if gas.is_usable_for_pm1() {
            return Some(gas);
        }
    }

    let legacy_address =
        read_u32(data, legacy_offset) as u64;

    if legacy_address == 0 {
        return None;
    }

    Some(GenericAddress {
        address_space_id: ADDRESS_SPACE_SYSTEM_IO,
        register_bit_width: register_length.saturating_mul(8),
        register_bit_offset: 0,
        access_size: access_size_from_length(register_length),
        address: legacy_address,
    })
}

/// GASを読み込む。
fn read_gas(
    data: &[u8],
    offset: usize,
) -> Option<GenericAddress> {
    let end = offset.checked_add(12)?;

    if end > data.len() {
        return None;
    }

    let address = read_u64(data, offset + 4);

    if address == 0 {
        return None;
    }

    Some(GenericAddress {
        address_space_id: data[offset],
        register_bit_width: data[offset + 1],
        register_bit_offset: data[offset + 2],
        access_size: data[offset + 3],
        address,
    })
}

fn read_optional_u64(
    data: &[u8],
    offset: usize,
) -> Option<u64> {
    let end = offset.checked_add(8)?;

    if end > data.len() {
        return None;
    }

    Some(read_u64(data, offset))
}

/// System I/Oの従来形式からGASのAccessSizeを推定する。
///
/// 0 = Undefined
/// 1 = Byte
/// 2 = Word
/// 3 = DWord
/// 4 = QWord
fn access_size_from_length(length: u8) -> u8 {
    match length {
        1 => 1,
        2 => 2,
        4 => 3,
        8 => 4,
        _ => 0,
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

fn read_u16(data: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([
        data[offset],
        data[offset + 1],
    ])
}