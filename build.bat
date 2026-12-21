@echo off
rem Builds LoL Remote and copies LoLRemote.exe to the project root.
cd /d "%~dp0"
cargo build --release || goto :done
copy /y target\release\LoLRemote.exe LoLRemote.exe
:done
pause
