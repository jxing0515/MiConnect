[CmdletBinding()]
param([switch]$Offline)
$ErrorActionPreference = 'Stop'
$oldFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    # Strip absolute build paths from Rust source locations, including dependencies.
    $sep = [char]31
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
    $flags = @("--remap-path-prefix=$HOME=/user", "--remap-path-prefix=$cargoHome=/cargo", "--remap-path-prefix=$PWD=/miconnect")
    if ($oldFlags) { $flags = @($oldFlags) + $flags }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join $sep
    $options = @('build','--locked','--release','--bin','MiConnect','--target-dir','target')
    if ($Offline) { $options += '--offline' }
    & cargo @options
    if ($LASTEXITCODE) { throw "cargo build failed: $LASTEXITCODE" }
    $exe = Get-Item 'target/release/MiConnect.exe'
    if ($exe.VersionInfo.ProductName -ne 'MiConnect') { throw 'Missing Windows resources' }
    $out = New-Item -ItemType Directory -Path 'dist' -Force
    Copy-Item -LiteralPath $exe.FullName -Destination $out.FullName -Force
    $hash = (Get-FileHash 'dist/MiConnect.exe' -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  MiConnect.exe" | Set-Content 'dist/MiConnect.exe.sha256' -Encoding ASCII
    Write-Output "$hash  dist/MiConnect.exe"
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $oldFlags
    Pop-Location
}
