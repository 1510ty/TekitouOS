use core::arch::asm;
use core::sync::atomic::{
    AtomicBool,
    Ordering,
};

const DATA_PORT: u16 = 0x60;
const STATUS_PORT: u16 = 0x64;

const STATUS_OUTPUT_FULL: u8 = 1 << 0;
const STATUS_INPUT_FULL: u8 = 1 << 1;

const CONTROLLER_TIMEOUT: usize = 1_000_000;

static INITIALIZED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy)]
pub enum InitError {
    AlreadyInitialized,
    InputTimeout,
    OutputTimeout,
    PortTestFailed(u8),
    UnexpectedResponse(u8),
    ResendLimit,
}

#[inline(always)]
unsafe fn inb(port: u16) -> u8 {
    let value: u8;

    asm!(
    "in al, dx",
    in("dx") port,
    out("al") value,
    options(nomem, nostack, preserves_flags)
    );

    value
}

#[inline(always)]
unsafe fn outb(port: u16, value: u8) {
    asm!(
    "out dx, al",
    in("dx") port,
    in("al") value,
    options(nomem, nostack, preserves_flags)
    );
}

fn wait_input_empty() -> Result<(), InitError> {
    for _ in 0..CONTROLLER_TIMEOUT {
        let status = unsafe {
            inb(STATUS_PORT)
        };

        if status & STATUS_INPUT_FULL == 0 {
            return Ok(());
        }

        core::hint::spin_loop();
    }

    Err(InitError::InputTimeout)
}

fn wait_output_full() -> Result<(), InitError> {
    for _ in 0..CONTROLLER_TIMEOUT {
        let status = unsafe {
            inb(STATUS_PORT)
        };

        if status & STATUS_OUTPUT_FULL != 0 {
            return Ok(());
        }

        core::hint::spin_loop();
    }

    Err(InitError::OutputTimeout)
}

fn write_command(command: u8) -> Result<(), InitError> {
    wait_input_empty()?;

    unsafe {
        outb(STATUS_PORT, command);
    }

    Ok(())
}

fn write_data(data: u8) -> Result<(), InitError> {
    wait_input_empty()?;

    unsafe {
        outb(DATA_PORT, data);
    }

    Ok(())
}

fn read_data() -> Result<u8, InitError> {
    wait_output_full()?;

    Ok(unsafe {
        inb(DATA_PORT)
    })
}

/// コントローラのConfiguration Byteを書き換える。
fn write_configuration(config: u8) -> Result<(), InitError> {
    write_command(0x60)?;
    write_data(config)?;

    Ok(())
}

/// キーボードへコマンドを送信しACKを確認する。
fn send_keyboard_byte(byte: u8) -> Result<(), InitError> {
    for _ in 0..3 {
        write_data(byte)?;

        match read_data()? {
            0xFA => return Ok(()), // ACK
            0xFE => continue,      // RESEND

            other => {
                return Err(
                    InitError::UnexpectedResponse(other)
                );
            }
        }
    }

    Err(InitError::ResendLimit)
}

/// PS/2コントローラとキーボードを初期化する。
pub fn init() -> Result<(), InitError> {
    if INITIALIZED.load(Ordering::Acquire) {
        return Err(InitError::AlreadyInitialized);
    }

    // キーボード・マウスポートを無効化。
    write_command(0xAD)?;
    write_command(0xA7)?;

    // 古い出力データを破棄。
    for _ in 0..32 {
        let status = unsafe {
            inb(STATUS_PORT)
        };

        if status & STATUS_OUTPUT_FULL == 0 {
            break;
        }

        unsafe {
            let _ = inb(DATA_PORT);
        }
    }

    // Configuration Byteを読み込む。
    write_command(0x20)?;

    let mut config = read_data()?;

    // IRQ1/IRQ12を無効化。
    config &= !((1 << 0) | (1 << 1));

    // キーボードポートのクロックを有効化。
    config &= !(1 << 4);

    // Set 2 -> Set 1変換を有効化。
    config |= 1 << 6;

    write_configuration(config)?;

    // キーボードポートのインターフェーステスト。
    write_command(0xAB)?;

    let test_result = read_data()?;

    if test_result != 0 {
        return Err(
            InitError::PortTestFailed(test_result)
        );
    }

    // キーボードポートを有効化。
    write_command(0xAE)?;

    // スキャンを一旦停止。
    send_keyboard_byte(0xF5)?;

    // スキャンコードセット2を指定。
    send_keyboard_byte(0xF0)?;
    send_keyboard_byte(0x02)?;

    // スキャンを再開。
    send_keyboard_byte(0xF4)?;

    // IRQ1を有効化。
    config |= 1 << 0;

    write_configuration(config)?;

    INITIALIZED.store(true, Ordering::Release);

    Ok(())
}

/// IRQ1から呼び出す。受信した1バイトを返す。
pub(super) unsafe fn read_scancode() -> u8 {
    inb(DATA_PORT)
}