# Downloads the OCR models and the ONNX Runtime library listed in data/models/manifest.toml
# (A.30, experimental; D-04, D-40) and prints the SHA-256 of every file. Windows counterpart
# of fetch-models.sh. Needs tar.exe (Windows 10 1803 and later).
#
#   models    -> vendor/models/<file>
#   runtime   -> vendor/onnxruntime/<target>/   (the library path is `library` in the manifest)
#
# vendor/ is git ignored. The owner runs this by hand; no build step calls it. A file whose
# `sha256` in the manifest is filled in must match it, else the script stops. A file whose
# `sha256` is empty is downloaded and its checksum printed: check the file, then enter the
# checksum in the manifest. DimoMark loads no model with an empty or wrong checksum.
#
# Usage: ./scripts/fetch-models.ps1 [-All] [<target>...]
#   no argument   models and the runtime of the host target (win-x64 or win-arm64)
#   -All          models and the runtime of every target in the manifest
#   <target>      models and the runtime of these targets
[CmdletBinding()]
param(
    [switch]$All,
    [Parameter(ValueFromRemainingArguments = $true)][string[]]$Targets
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'

$Root = Split-Path -Parent $PSScriptRoot
$Manifest = Join-Path $Root 'data/models/manifest.toml'
$Models = Join-Path $Root 'vendor/models'
$Runtime = Join-Path $Root 'vendor/onnxruntime'

# Parses the simple manifest format: top level keys and [section] headers.
function Read-Manifest {
    $sections = [ordered]@{ '' = @{} }
    $current = ''
    foreach ($line in Get-Content -LiteralPath $Manifest) {
        if ($line -match '^\s*#' -or $line -match '^\s*$') { continue }
        if ($line -match '^\[([^\]]+)\]\s*$') {
            $current = $Matches[1]
            $sections[$current] = @{}
            continue
        }
        if ($line -match '^\s*([A-Za-z0-9_]+)\s*=\s*"([^"]*)"') {
            $sections[$current][$Matches[1]] = $Matches[2]
        }
    }
    return $sections
}

function Get-HostTarget {
    $arch = $env:PROCESSOR_ARCHITECTURE
    if ($env:PROCESSOR_ARCHITEW6432) { $arch = $env:PROCESSOR_ARCHITEW6432 }
    switch ($arch) {
        'AMD64' { return 'win-x64' }
        'ARM64' { return 'win-arm64' }
        default { throw "unsupported architecture: $arch" }
    }
}

function Get-Sha256([string]$Path) {
    return (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLowerInvariant()
}

# Checks $Path against $Expected (may be empty) and prints the result. Throws on a mismatch.
function Test-Checksum([string]$Name, [string]$Path, [string]$Expected) {
    $actual = Get-Sha256 $Path
    if ([string]::IsNullOrEmpty($Expected)) {
        Write-Host "${Name}: sha256 = `"$actual`"   (not in the manifest yet: check the file, then enter it)"
    }
    elseif ($actual -ne $Expected) {
        throw "${Name}: checksum mismatch`n  expected $Expected`n  actual   $actual"
    }
    else {
        Write-Host "${Name}: sha256 matches the manifest"
    }
}

function Get-Model($Cfg, [string]$Role) {
    $m = $Cfg["models.$Role"]
    if ($null -eq $m -or -not $m.file -or -not $m.url) { throw "model '$Role' is not in $Manifest" }
    New-Item -ItemType Directory -Force -Path $Models | Out-Null
    $dest = Join-Path $Models $m.file
    if ($m.sha256 -and (Test-Path -LiteralPath $dest) -and ((Get-Sha256 $dest) -eq $m.sha256)) {
        Write-Host "$($m.file): up to date ($dest)"
        return
    }
    $part = "$dest.part"
    Write-Host "$($m.file): downloading $($m.url)"
    Invoke-WebRequest -UseBasicParsing -Uri $m.url -OutFile $part
    try {
        Test-Checksum $m.file $part $m.sha256
    }
    catch {
        Remove-Item -Force -LiteralPath $part
        throw
    }
    Move-Item -Force -LiteralPath $part -Destination $dest
}

function Get-Runtime($Cfg, [string]$Target) {
    $t = $Cfg["runtime.$Target"]
    if ($null -eq $t -or -not $t.archive -or -not $t.library) {
        $known = ($Cfg.Keys | Where-Object { $_ -like 'runtime.*' } | ForEach-Object { $_.Substring(8) }) -join ' '
        throw "unknown target '$Target' (known: $known)"
    }
    $dest = Join-Path $Runtime $Target
    $stamp = Join-Path $dest '.sha256'
    $library = Join-Path $dest $t.library
    if ($t.sha256 -and (Test-Path -LiteralPath $stamp) -and (Test-Path -LiteralPath $library) -and
        ((Get-Content -LiteralPath $stamp -Raw).Trim() -eq $t.sha256)) {
        Write-Host "onnxruntime ${Target}: up to date ($dest)"
        return
    }
    New-Item -ItemType Directory -Force -Path $Runtime | Out-Null
    $tmp = Join-Path $Runtime (".fetch-$Target-" + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
        $archive = Join-Path $tmp $t.archive
        Write-Host "onnxruntime ${Target}: downloading $($t.archive)"
        Invoke-WebRequest -UseBasicParsing -Uri "$($Cfg['runtime'].base_url)/$($t.archive)" -OutFile $archive
        Test-Checksum "onnxruntime $Target ($($t.archive))" $archive $t.sha256
        $out = Join-Path $tmp 'out'
        New-Item -ItemType Directory -Path $out | Out-Null
        tar -xf $archive -C $out
        if ($LASTEXITCODE -ne 0) { throw "onnxruntime ${Target}: tar failed with exit code $LASTEXITCODE" }
        if (-not (Test-Path -LiteralPath (Join-Path $out $t.library))) {
            throw "onnxruntime ${Target}: $($t.library) missing in $($t.archive)"
        }
        Set-Content -LiteralPath (Join-Path $out '.sha256') -Value (Get-Sha256 $archive) -NoNewline
        if (Test-Path -LiteralPath $dest) { Remove-Item -Recurse -Force -LiteralPath $dest }
        Move-Item -LiteralPath $out -Destination $dest
        Write-Host "onnxruntime ${Target}: installed $library"
    }
    finally {
        if (Test-Path -LiteralPath $tmp) { Remove-Item -Recurse -Force -LiteralPath $tmp }
    }
}

$cfg = Read-Manifest
if ($All) {
    $list = @($cfg.Keys | Where-Object { $_ -like 'runtime.*' } | ForEach-Object { $_.Substring(8) })
}
elseif ($Targets -and $Targets.Count -gt 0) {
    $list = $Targets
}
else {
    $list = @(Get-HostTarget)
}
foreach ($role in 'detection', 'recognition', 'dictionary') { Get-Model $cfg $role }
foreach ($t in $list) { Get-Runtime $cfg $t }

Write-Host ''
Write-Host "Done. Enter every printed checksum that is not in $Manifest yet, then build with"
Write-Host '  cargo build -p dimo-desktop --features ocr'
