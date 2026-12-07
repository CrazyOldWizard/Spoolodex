# Fails if an existing migration was modified or deleted, or if a migration
# filename does not follow the naming convention. Mirrors
# scripts/check-migrations.sh so it can be run locally before pushing.
#
#   .\scripts\check-migrations.ps1
#   .\scripts\check-migrations.ps1 -Base origin/main
#
# Why this exists: sqlx records a checksum per applied migration and refuses to
# start when one changes. That only fires when a new build meets an existing
# database, so catching it in review is far cheaper than during an upgrade.
[CmdletBinding()]
param(
    [string]$Base = 'origin/main'
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Push-Location $root
try {
    git rev-parse --verify --quiet "$Base^{commit}" 2>$null | Out-Null
    if ($LASTEXITCODE -ne 0) {
        Write-Error "Cannot resolve base ref '$Base'. Refusing to pass without comparing against something."
        exit 1
    }

    $failed = $false

    # M = modified, D = deleted, R = renamed.
    $changed = @(git diff --name-status --diff-filter=MDR "$Base...HEAD" -- migrations/ |
        Where-Object { $_ })
    if ($changed.Count -gt 0) {
        Write-Host "Existing migrations must never change once applied:" -ForegroundColor Red
        $changed | ForEach-Object { Write-Host "  $_" }
        Write-Host ""
        Write-Host "Add a new numbered migration instead. sqlx stores a checksum of"
        Write-Host "every applied migration and refuses to start against an existing"
        Write-Host "database if one changes."
        $failed = $true
    }

    $invalid = @(git ls-files migrations/ | Where-Object {
        (Split-Path $_ -Leaf) -notmatch '^\d{4}_.*\.sql$'
    })
    if ($invalid.Count -gt 0) {
        Write-Host ""
        Write-Host "Migration filenames must look like 000N_short_description.sql:" -ForegroundColor Red
        $invalid | ForEach-Object { Write-Host "  $_" }
        $failed = $true
    }

    if ($failed) { exit 1 }

    Write-Host "migrations are append-only and correctly named" -ForegroundColor Green
}
finally {
    Pop-Location
}
