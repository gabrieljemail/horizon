<#
.SYNOPSIS
Installs or updates a Pincel-Horizon client or server from a packaged folder.

.DESCRIPTION
Copies only files that changed. Each file it replaces or removes is kept under
.backup\<time>, and -Rollback puts the latest backup back. A pincel-ui file you
edited is left alone; the new one is written beside it as <name>.new. Worlds,
settings and prepared game files are never in a package, so they are not touched.

.EXAMPLE
.\deploy.ps1 -Role client -Target C:\Games\Pincel-Horizon

.EXAMPLE
.\deploy.ps1 -Role server -Target \\myserver\share\pincel-horizon

.EXAMPLE
.\deploy.ps1 -Role client -Target C:\Games\Pincel-Horizon -Rollback
#>
param(
    [Parameter(Mandatory)][ValidateSet('client', 'server')][string]$Role,
    [Parameter(Mandatory)][string]$Target,
    [string]$Source = $PSScriptRoot,
    [switch]$Rollback
)
$ErrorActionPreference = 'Stop'

New-Item -ItemType Directory -Force $Target | Out-Null
$Target = (Resolve-Path $Target).ProviderPath
$stateFile = Join-Path $Target 'installed.json'
$backups = Join-Path $Target '.backup'

# A running program's file cannot be replaced; find that out before changing anything.
foreach ($exe in Get-ChildItem $Target -Filter *.exe -File) {
    try { [IO.File]::Open($exe.FullName, 'Open', 'ReadWrite', 'None').Close() }
    catch { throw "$($exe.Name) is in use. Close it (or stop the server) and run this again." }
}

function Copy-To($from, $to) {
    New-Item -ItemType Directory -Force (Split-Path $to) | Out-Null
    Copy-Item -LiteralPath $from $to -Force
}

if ($Rollback) {
    $last = Get-ChildItem $backups -Directory -ErrorAction SilentlyContinue | Sort-Object Name | Select-Object -Last 1
    if (-not $last) { throw "There is no backup in $backups." }
    $plan = Get-Content "$($last.FullName)\plan.json" -Raw | ConvertFrom-Json
    foreach ($path in $plan.added) {
        Remove-Item -LiteralPath (Join-Path $Target $path) -Force -ErrorAction SilentlyContinue
    }
    foreach ($path in $plan.saved) {
        Copy-To (Join-Path "$($last.FullName)\files" $path) (Join-Path $Target $path)
    }
    if (Test-Path "$($last.FullName)\installed.json") { Copy-Item "$($last.FullName)\installed.json" $stateFile -Force }
    else { Remove-Item $stateFile -ErrorAction SilentlyContinue }
    Remove-Item $last.FullName -Recurse -Force
    "Rolled back the update made at $($last.Name)."
    return
}

$manifest = Get-Content (Join-Path $Source 'manifest.json') -Raw | ConvertFrom-Json
$old = @{}
if (Test-Path $stateFile) {
    foreach ($f in (Get-Content $stateFile -Raw | ConvertFrom-Json).files) { $old[$f.path] = $f.sha256 }
}
$new = [ordered]@{}
foreach ($f in $manifest.files) {
    if ($f.path.StartsWith("$Role/")) { $new[$f.path.Substring($Role.Length + 1)] = $f.sha256 }
}
if ($new.Count -eq 0) { throw "The package in $Source has no $Role files." }

# Check the whole package before touching the install.
foreach ($path in $new.Keys) {
    $from = Join-Path $Source "$Role\$path"
    if ((Get-FileHash -LiteralPath $from -Algorithm SHA256).Hash -ne $new[$path]) {
        throw "$from does not match the manifest. Copy the package again."
    }
}

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$backup = Join-Path $backups $stamp
$saved = [Collections.Generic.List[string]]::new()
$added = [Collections.Generic.List[string]]::new()
New-Item -ItemType Directory -Force $backup | Out-Null
if (Test-Path $stateFile) { Copy-Item $stateFile "$backup\installed.json" }

function Save-Plan {
    @{ saved = @($saved); added = @($added) } | ConvertTo-Json | Set-Content "$backup\plan.json"
}
function Save-Old($path) {
    Copy-To (Join-Path $Target $path) (Join-Path "$backup\files" $path)
    $saved.Add($path)
    Save-Plan
}

$changed = 0
foreach ($path in $new.Keys) {
    $to = Join-Path $Target $path
    if (Test-Path -LiteralPath $to) {
        $current = (Get-FileHash -LiteralPath $to -Algorithm SHA256).Hash
        if ($current -eq $new[$path]) { continue }
        $edited = $path.StartsWith('pincel-ui/') -and $current -ne $old[$path]
        if ($edited) {
            if (Test-Path -LiteralPath "$to.new") { Save-Old "$path.new" } else { $added.Add("$path.new") }
            Copy-To (Join-Path $Source "$Role\$path") "$to.new"
            Write-Warning "$path has your edits; the new version is $path.new"
            Save-Plan
            continue
        }
        Save-Old $path
    }
    else {
        $added.Add($path)
        Save-Plan
    }
    Copy-To (Join-Path $Source "$Role\$path") $to
    $changed++
}
foreach ($path in $old.Keys) {
    $to = Join-Path $Target $path
    if (-not $new.Contains($path) -and (Test-Path -LiteralPath $to)) {
        Save-Old $path
        Remove-Item -LiteralPath $to -Force
        $changed++
    }
}

if ($changed -eq 0 -and $added.Count -eq 0) {
    Remove-Item $backup -Recurse -Force
    "Already up to date ($($manifest.version))."
    return
}
Save-Plan
@{
    version = $manifest.version
    files   = @($new.Keys | ForEach-Object { @{ path = $_; sha256 = $new[$_] } })
} | ConvertTo-Json -Depth 4 | Set-Content $stateFile
"Installed $Role $($manifest.version): $changed file(s) changed."
