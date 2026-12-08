<#
.SYNOPSIS
  Packs the optional «Монитор» module (spec 1.4 section 4.1): dist\Ven4Docking-Monitor-<ver>.zip

.DESCRIPTION
  Layout of the zip:
    driver\MttVDD.inf, driver\MttVDD.dll, driver\mttvdd.cat, driver\vdd_settings.xml, driver\LICENSE  (from monitor\vdd\)
    module.json = {"module":"monitor","id":"monitor","version":"<ver>","requires":"<ver>","minVen4Docking":"<ver>",
                   "files":{"driver/MttVDD.inf":"<sha256>",…}}
  ("module"/"requires" — the 1.4 contract; "id"/"minVen4Docking" — the same values under the names of the camera
  module.json, so readers of either form agree.) The driver files are copied byte for byte: the catalog signs them.
  Called by build.ps1; can be run alone to check the package (needs only PowerShell).
  Prints the path of the zip.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$Version,
    [string]$Root = (Split-Path $PSScriptRoot),
    [string]$Dist = (Join-Path (Split-Path $PSScriptRoot) 'dist')
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if ($Version -notmatch '^\d{1,5}\.\d{1,5}\.\d{1,5}$') { throw "Bad version: $Version" }
$source = Join-Path $Root 'monitor\vdd'
$driverFiles = @('MttVDD.inf', 'MttVDD.dll', 'mttvdd.cat', 'vdd_settings.xml', 'LICENSE')
foreach ($name in $driverFiles) {
    if (-not (Test-Path (Join-Path $source $name))) { throw "monitor\vdd\$name not found" }
}
# a driver that lost its signature must not reach a release (Authenticode on Windows only; CI runs on Windows)
if ($IsWindows -or $PSVersionTable.PSEdition -eq 'Desktop') {
    foreach ($name in @('MttVDD.dll', 'mttvdd.cat')) {
        $sig = Get-AuthenticodeSignature (Join-Path $source $name)
        if ($sig.Status -ne 'Valid') { throw "monitor\vdd\${name}: signature $($sig.Status)" }
    }
}

New-Item -ItemType Directory -Force $Dist | Out-Null
$stage = Join-Path $Dist 'monitor-stage'
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
$driverStage = Join-Path $stage 'driver'
New-Item -ItemType Directory -Force $driverStage | Out-Null

$files = [ordered]@{}
foreach ($name in $driverFiles) {
    $dst = Join-Path $driverStage $name
    Copy-Item (Join-Path $source $name) $dst
    $files["driver/$name"] = (Get-FileHash $dst -Algorithm SHA256).Hash.ToLowerInvariant()
}
# module.json: the editor checks every file against it before laying the module out (contract, spec 1.4 section 13)
$module = [ordered]@{
    module = 'monitor'; id = 'monitor'; version = $Version; requires = $Version; minVen4Docking = $Version; files = $files
}
[IO.File]::WriteAllText((Join-Path $stage 'module.json'), ($module | ConvertTo-Json -Compress -Depth 4), [Text.UTF8Encoding]::new($false))

# entries with forward slashes (driver/…): Compress-Archive on Windows PowerShell 5 writes backslashes
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$zip = Join-Path $Dist "Ven4Docking-Monitor-$Version.zip"
if (Test-Path $zip) { Remove-Item $zip -Force }
$archive = [IO.Compression.ZipFile]::Open($zip, [IO.Compression.ZipArchiveMode]::Create)
try {
    [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $stage 'module.json'), 'module.json',
        [IO.Compression.CompressionLevel]::Optimal)
    foreach ($name in $driverFiles) {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $driverStage $name), "driver/$name",
            [IO.Compression.CompressionLevel]::Optimal)
    }
} finally {
    $archive.Dispose()
}
$zip
