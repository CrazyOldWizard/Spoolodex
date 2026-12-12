# Builds Spoolodex release artifacts.
#
#   .\scripts\package.ps1                     # linux arm64 (Pi 3/4/5/Zero 2 W)
#   .\scripts\package.ps1 -Target linux-armv7  # Pi 2
#   .\scripts\package.ps1 -Target linux-amd64
#   .\scripts\package.ps1 -Target windows-amd64
#   .\scripts\package.ps1 -Target all
#
# Linux artifacts are tarballs including the systemd unit and installer.
# The Windows artifact is a zip containing just the executable.
#
# macOS is not built here: cross-compiling to Darwin needs Apple tooling, so the
# release workflow builds it on macOS runners instead.
[CmdletBinding()]
param(
    [ValidateSet('linux-arm64', 'linux-armv7', 'linux-amd64', 'windows-amd64', 'all')]
    [string]$Target = 'linux-arm64'
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Push-Location $root

# sqlx fingerprints every migration by its raw bytes, so a CRLF copy of the same
# file yields a binary that refuses to start against a database migrated by an LF
# build ("migration 1 was previously applied but has been modified"). That fails
# only after deployment, so check before building.
function Assert-MigrationsUseLf {
    $bad = @()
    Get-ChildItem -Path (Join-Path $root 'migrations') -Filter '*.sql' -File | ForEach-Object {
        $bytes = [System.IO.File]::ReadAllBytes($_.FullName)
        for ($i = 1; $i -lt $bytes.Length; $i++) {
            if ($bytes[$i] -eq 10 -and $bytes[$i - 1] -eq 13) { $bad += $_.Name; break }
        }
    }
    if ($bad.Count -gt 0) {
        throw ('CRLF line endings in {0}. Migration bytes are part of the schema fingerprint; convert with "git add --renormalize ." and rebuild.' -f ($bad -join ', '))
    }
}

$matrix = [ordered]@{
    'linux-arm64'   = @{ Rust = 'aarch64-unknown-linux-musl'; Deploy = $true }
    'linux-armv7'   = @{ Rust = 'armv7-unknown-linux-musleabihf'; Deploy = $true }
    'linux-amd64'   = @{ Rust = 'x86_64-unknown-linux-musl'; Deploy = $true }
    'windows-amd64' = @{ Rust = 'x86_64-pc-windows-gnu'; Deploy = $false }
}

function Get-Version {
    $line = Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"(.+)"' |
        Select-Object -First 1
    if ($line) { $line.Matches.Groups[1].Value } else { '0.0.0' }
}

function Build-Target {
    param([string]$Name, [hashtable]$Spec)

    $rustTarget = $Spec.Rust
    $isWindows = $rustTarget -like '*windows*'

    Write-Host ""
    Write-Host "==> $Name ($rustTarget)" -ForegroundColor Cyan

    if ($isWindows) {
        # The MSVC toolchain needs the C++ workload; the GNU one only needs
        # MinGW-w64. Locally the GNU build is the reliable option; CI uses
        # MSVC natively on windows-latest.
        rustup run stable-x86_64-pc-windows-gnu cargo build --release --target $rustTarget
    }
    else {
        if (-not (Get-Command cargo-zigbuild -ErrorAction SilentlyContinue)) {
            throw "cargo-zigbuild is missing. Install it with: cargo install cargo-zigbuild"
        }
        rustup target add $rustTarget | Out-Null
        cargo zigbuild --release --target $rustTarget
    }
    if ($LASTEXITCODE -ne 0) { throw "build failed for $Name" }

    $ext = if ($isWindows) { '.exe' } else { '' }
    $binary = Join-Path $root "target\$rustTarget\release\spoolodex$ext"
    if (-not (Test-Path $binary)) { throw "no binary at $binary" }

    # Placeholder-binary guard: the same trap that broke the Docker build.
    $size = (Get-Item $binary).Length
    if ($size -lt 1MB) {
        throw "binary at $binary is only $size bytes; that is not a real build"
    }

    $version = Get-Version
    $stage = Join-Path $root "dist\spoolodex-$version-$rustTarget"
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Path $stage -Force | Out-Null

    Copy-Item $binary (Join-Path $stage "spoolodex$ext")

    if ($Spec.Deploy) {
        Copy-Item (Join-Path $root 'deploy\spoolodex.service') $stage
        Copy-Item (Join-Path $root 'deploy\scanner.conf') $stage
        Copy-Item (Join-Path $root 'deploy\install.sh') $stage
        Copy-Item (Join-Path $root 'docs') (Join-Path $stage 'docs') -Recurse

        # Anything that runs on Linux must not carry CRLF. The executable bit
        # cannot be set from Windows, so the docs invoke this as
        # `sudo bash ./install.sh` rather than `./install.sh`.
        $path = Join-Path $stage 'install.sh'
        $text = [System.IO.File]::ReadAllText($path) -replace "`r`n", "`n"
        [System.IO.File]::WriteAllText($path, $text)
    }

    $archive = if ($isWindows) { "$stage.zip" } else { "$stage.tar.gz" }
    if (Test-Path $archive) { Remove-Item $archive -Force }

    if ($isWindows) {
        Compress-Archive -Path $stage -DestinationPath $archive -Force
    }
    else {
        tar -czf $archive -C (Split-Path -Parent $stage) (Split-Path -Leaf $stage)
        if ($LASTEXITCODE -ne 0) { throw "tar failed for $Name" }
    }

    $mb = [math]::Round((Get-Item $archive).Length / 1MB, 2)
    $binMb = [math]::Round($size / 1MB, 2)
    Write-Host "    -> $archive ($mb MB, binary $binMb MB)" -ForegroundColor Green

    # The archive is what ships; keep dist/ to just archives.
    Remove-Item $stage -Recurse -Force
    return $archive
}

try {
    Assert-MigrationsUseLf
    $targets = if ($Target -eq 'all') { $matrix.Keys } else { @($Target) }
    $built = @()
    foreach ($name in $targets) {
        $built += Build-Target -Name $name -Spec $matrix[$name]
    }

    Write-Host ""
    Write-Host "Built:" -ForegroundColor Green
    $built | ForEach-Object { Write-Host "  $_" }
    Write-Host ""
    Write-Host "macOS builds come from the release workflow (native runners)."
}
finally {
    Pop-Location
}
