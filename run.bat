echo [1/5] Building bootloader...
cargo build -p bootloader --target x86_64-unknown-uefi --release
if errorlevel 1 exit /b 1

echo [2/5] Building kernel...
cargo build -p kernel --target x86_64-unknown-none --release
if errorlevel 1 exit /b 1

echo [3/5] Signing bootloader...
wsl.exe --exec bash /mnt/c/Users/1510ty/RustroverProjects/TekitouOS/sign_bootloader.sh
if errorlevel 1 exit /b 1

echo [4/5] Preparing EFI files...
copy /Y target\x86_64-unknown-none\release\kernel esp\kernel.elf
if errorlevel 1 exit /b 1

echo [5/5] Starting QEMU...
start "" "C:\Program Files\qemu\qemu-system-x86_64.exe" ^
    -machine q35,smm=on ^
    -m 1G ^
    -global driver=cfi.pflash01,property=secure,value=on ^
    -drive "if=pflash,format=raw,unit=0,file=edk2-x86_64-secure-code.fd,readonly=on" ^
    -drive "if=pflash,format=raw,unit=1,file=edk2-i386-vars.fd" ^
    -drive "format=raw,file=fat:rw:esp" ^
    -no-reboot ^
    -no-shutdown ^
    -d int -D qemu-int.log ^
        -serial stdio 

        @REM     -monitor stdio

endlocal
