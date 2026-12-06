# Builds a Spoolodex release for a Raspberry Pi and packages it as a tarball.
#
#   .\scripts\package-pi.ps1                 # arm64 (Pi 3 / 4 / 5 / Zero 2 W)
#   .\scripts\package-pi.ps1 -Target armv7   # Pi 2
#
# Output: dist\spoolodex-<version>-<target>.tar.gz containing the binary, the
# systemd unit, and install.sh.
[CmdletBinding()]
param(
    [ValidateSet('aarch64', 'armv7')]
    [string]$Target = 'aarch64'
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Push-Location $root
try {
    $rustTarget = switch ($Target) {
        'aarch64' { 'aarch64-unknown-linux-musl' }
        'armv7' { 'armv7-unknown-linux-musleabihf' }
    }

    foreach ($tool in @('cargo', 'rustup', 'tar')) {
        if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
            throw "$tool is not on PATH."
        }
    }

    if (-not (Get-Command cargo-zigbuild -ErrorAction SilentlyContinue)) {
        throw "cargo-zigbuild is missing. Install it with: cargo install cargo-zigbuild"
    }

    Write-Host "Adding target $rustTarget"
    rustup target add $rustTarget | Out-Null

    Write-Host "Building release for $rustTarget"
    cargo zigbuild --release --target $rustTarget
    if ($LASTEXITCODE -ne 0) { throw "cargo zigbuild failed" }

    $binary = Join-Path $root "target\$rustTarget\release\spoolodex"
    if (-not (Test-Path $binary)) { throw "Build produced no binary at $binary" }

    $version = (Select-String -Path (Join-Path $root 'Cargo.toml') -Pattern '^version\s*=\s*"(.+)"' |
        Select-Object -First 1).Matches.Groups[1].Value
    if (-not $version) { $version = '0.0.0' }

    $stage = Join-Path $root "dist\spoolodex-$version-$rustTarget"
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Path $stage -Force | Out-Null

    Copy-Item $binary (Join-Path $stage 'spoolodex')
    Copy-Item (Join-Path $root 'deploy\spoolodex.service') $stage
    Copy-Item (Join-Path $root 'deploy\install.sh') $stage
    Copy-Item (Join-Path $root 'docs') (Join-Path $stage 'docs') -Recurse

    # git-friendly line endings for anything that runs on the Pi.
    foreach ($shellFile in @('install.sh')) {
        $path = Join-Path $stage $shellFile
        $text = [System.IO.File]::ReadAllText($path) -replace "`r`n", "`n"
        [System.IO.File]::WriteAllText($path, $text)
    }

    $archive = "$stage.tar.gz"
    if (Test-Path $archive) { Remove-Item $archive -Force }
    tar -czf $archive -C (Split-Path -Parent $stage) (Split-Path -Leaf $stage)
    if ($LASTEXITCODE -ne 0) { throw "tar failed" }

    $sizeMb = [math]::Round((Get-Item $archive).Length / 1MB, 2)
    Write-Host ""
    Write-Host "Built $archive ($sizeMb MB)" -ForegroundColor Green
    Write-Host ""
    Write-Host "Next:"
    Write-Host "  scp `"$archive`" pi@<pi-address>:/tmp/"
    Write-Host "  ssh pi@<pi-address>"
    Write-Host "  tar -xzf /tmp/$(Split-Path -Leaf $archive) -C /tmp"
    Write-Host "  cd /tmp/$(Split-Path -Leaf $stage) && sudo ./install.sh"
}
finally {
    Pop-Location
}
