<#
.SYNOPSIS
Builds Pincel-Horizon and lays out the client and server packages.

.PARAMETER Out
Where the packages go: client\, server\ and manifest.json.

.PARAMETER JavaHome
A JDK 25, for compiling the preparer's exporters.

.PARAMETER SkipBuild
Package what target\release already holds.
#>
param(
    [string]$Out = (Join-Path $PSScriptRoot '..\..\Sunray'),
    [string]$JavaHome = $env:JAVA_HOME,
    [switch]$SkipBuild
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

function Invoke-Cargo {
    & cargo @args
    if ($LASTEXITCODE -ne 0) { throw "cargo $args failed" }
}

if ($JavaHome) {
    $env:JAVA_HOME = $JavaHome
    $env:PATH = "$JavaHome\bin;$env:PATH"
}

Push-Location $repo
try {
    if (-not $SkipBuild) {
        Invoke-Cargo build --release -p horizon-game -p horizon-prepare -p horizon-server
        Push-Location launcher
        try { Invoke-Cargo build --release --bin sunray-launcher } finally { Pop-Location }
    }
    # The packager also wants the control tool, the wasm mod library and the
    # compiled exporters. The control tool gets a short target folder, since
    # its build passes Windows' path limit under the checkout.
    $ctlTarget = Join-Path $env:TEMP 'phc'
    Invoke-Cargo build --release -p horizon-ctl --bin horizon-ctl --target-dir $ctlTarget
    Copy-Item "$ctlTarget\release\horizon-ctl.exe" target\release -Force
    Invoke-Cargo run --locked -p cargo-horizon-mod -- wasm-std target\release\horizon-wasm-std.wasm

    $printed = & cargo run --release -p horizon-prepare -- compile-exporters --root $repo
    if ($LASTEXITCODE -ne 0) { throw 'compile-exporters failed' }
    $bundle = ($printed | Select-Object -Last 1).Trim()
    if ((Resolve-Path $bundle).Path -ne (Join-Path $repo 'exporters')) {
        New-Item -ItemType Directory -Force exporters | Out-Null
        Copy-Item "$bundle\server", "$bundle\client", "$bundle\manifest.json" exporters -Recurse -Force
    }

    New-Item -ItemType Directory -Force $Out | Out-Null
    $Out = (Resolve-Path $Out).Path
    $stage = Join-Path $Out '.stage'

    # Horizon's own packaging decides which files ship beside each program.
    Invoke-Cargo xtask package target\release\horizon-client.exe "$stage\client"
    Invoke-Cargo xtask package-server target\release\horizon-client.exe "$stage\server"

    $client = "$stage\client"
    Copy-Item target\release\horizon-prepare.exe $client
    Move-Item "$client\horizon-client.exe" "$client\Pincel-Horizon.exe" -Force
    Copy-Item launcher\target\release\sunray-launcher.exe "$client\Pincel-Horizon-Launcher.exe"
    Copy-Item pincel-ui "$client\pincel-ui" -Recurse -Force

    $server = "$stage\server"
    Copy-Item target\release\horizon-server.exe, target\release\horizon-prepare.exe $server

    foreach ($role in 'client', 'server') {
        Copy-Item "$PSScriptRoot\$role\*" "$stage\$role" -Recurse -Force
        Copy-Item LICENSE, THIRD_PARTY_NOTICES.md "$stage\$role" -Force
    }

    # Swap the finished folders in, so a failed run leaves the last packages whole.
    foreach ($role in 'client', 'server') {
        if (Test-Path "$Out\$role") { Remove-Item "$Out\$role" -Recurse -Force }
        Move-Item "$stage\$role" "$Out\$role"
    }
    Remove-Item $stage -Recurse -Force
    Copy-Item "$PSScriptRoot\deploy.ps1" $Out -Force

    $files = foreach ($role in 'client', 'server') {
        Get-ChildItem "$Out\$role" -Recurse -File | ForEach-Object {
            [ordered]@{
                path   = $_.FullName.Substring($Out.Length + 1).Replace('\', '/')
                sha256 = (Get-FileHash $_.FullName -Algorithm SHA256).Hash
            }
        }
    }
    [ordered]@{
        name    = 'Pincel-Horizon'
        version = Get-Date -Format 'yyyyMMdd-HHmm'
        commit  = (git rev-parse --short HEAD)
        files   = @($files)
    } | ConvertTo-Json -Depth 4 | Set-Content "$Out\manifest.json"
    "Packaged $($files.Count) files into $Out"
}
finally { Pop-Location }
