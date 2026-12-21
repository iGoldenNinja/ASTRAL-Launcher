# Dot-source in a fresh x64 MSVC PowerShell developer shell at the kit root.
$env:RUSTUP_TOOLCHAIN = '1.98.1-x86_64-pc-windows-msvc'
$env:VODKA_BUILD_ID = 'ASTRAL-1.2.1'
$env:ASTRAL_TEST_APP = $env:ASTRAL_RELEASE_TEST = $null
$env:RUSTFLAGS = $null
$env:LARP_OPUS_SRC = $null
$env:LARP_DEFLATE_SRC = $null
$env:COREPACK_ENABLE_AUTO_PIN = '0'
# Set the full path to the x64 DXC compiler here when building the engine
# if the SDK's dxc.exe cannot be discovered automatically.
# $env:DXC = 'C:\tools\dxc\bin\x64\dxc.exe'
