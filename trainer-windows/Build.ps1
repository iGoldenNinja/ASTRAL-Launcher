# Run from an x64 Visual Studio Native Tools shell, using PowerShell.
# Everything is built in the output directory. No downloads or game launch.
[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Output,[switch]$RunTests,[switch]$Art)
$ErrorActionPreference="Stop"
$src=Join-Path $PSScriptRoot "source"
$inc=Join-Path $PSScriptRoot "SDK\inc"
$lib=Join-Path $PSScriptRoot "SDK\lib\ViceHook.lib"
$target=[IO.Path]::GetFullPath($Output)
if(Test-Path -LiteralPath $target){
    if((Get-Item -LiteralPath $target).Attributes -band [IO.FileAttributes]::ReparsePoint){throw "Output link refused"}
    if(Get-ChildItem -LiteralPath $target -Force){throw "Supply an empty output directory"}
}else{
    New-Item -ItemType Directory -Path $target|Out-Null
}
Push-Location -LiteralPath $target
try {
    $flags=@("/nologo","/std:c++20","/permissive-","/utf-8","/W4","/WX","/wd4324","/EHsc","/MT","/O2","/Gy","/GS","/guard:cf","/I$inc","/I$src")
    $linker=@("/Brepro","/INCREMENTAL:NO","/OPT:REF","/OPT:ICF","/GUARD:CF","/DYNAMICBASE","/HIGHENTROPYVA","/NXCOMPAT")
    & cl.exe @flags /LD "$src\trainer.cpp" $lib user32.lib /link /out:Astral.asi @linker
    if($LASTEXITCODE){throw "Trainer build failed"}
    Get-FileHash -LiteralPath .\Astral.asi -Algorithm SHA256|ForEach-Object {Write-Output ("Astral.asi SHA-256 "+$_.Hash)}
    if($RunTests){
        & cl.exe @flags "$PSScriptRoot\validation\checks.cpp" $lib user32.lib delayimp.lib /link /out:checks.exe /DELAYLOAD:ViceHook.dll @linker
        if($LASTEXITCODE){throw "Test build failed"}
        & .\checks.exe
        if($LASTEXITCODE){throw "Offline checks failed"}
    }
    if($Art){
        $compiler=Join-Path $env:WINDIR "Microsoft.NET\Framework64\v4.0.30319\csc.exe"
        & $compiler /nologo /optimize /out:Art.exe /r:System.Drawing.dll "$src\Art.cs"
        if($LASTEXITCODE){throw "Artwork build failed"}
        New-Item -ItemType Directory -Path .\Astral|Out-Null
        & .\Art.exe (Join-Path $target "Astral")
        if($LASTEXITCODE){throw "Artwork generation failed"}
    }
} finally {Pop-Location}

