@echo off
rem Builds the tray app and copies LoLRemote.exe to the project root.
cd /d "%~dp0"
cargo build --release --manifest-path tray\Cargo.toml || goto :done
copy /y tray\target\release\LoLRemote.exe LoLRemote.exe
:done
pause
