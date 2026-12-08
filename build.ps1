<#
.SYNOPSIS
  Local build of Ven4Docking: agent, panel, editor, launcher APK, NSIS installer and portable zip -> dist\

.DESCRIPTION
  dist\stage\ mirrors the installed folder (%LOCALAPPDATA%\Programs\Ven4Docking):
    ven4docking-agent.exe, Ven4Docking.exe + editor files, panel\ (built page), apk\ven4docking.apk + latest.json
  Results: dist\Ven4Docking-Setup-<ver>.exe, dist\Ven4Docking-<ver>.zip (portable copy of the installed folder),
  dist\ven4docking-launcher-<ver>.apk, dist\Ven4Docking-Camera-<ver>.zip (optional camera module),
  dist\Ven4Docking-Monitor-<ver>.zip (optional monitor module, tools\pack-monitor.ps1), dist\SHA256SUMS.

  The camera module package (spec 1.3 sections 5.1 and 11) is built only when both parts exist: vcam\ (Rust crate of
  ven4docking_vcam.dll) and android\camera\ (Gradle module of the phone APK). Without them the build goes on and
  says that the package was skipped. The installer never contains the module: the editor installs it.
  The monitor module package (spec 1.4 section 4.1) is made from monitor\vdd\ (signed Virtual Display Driver files)
  by tools\pack-monitor.ps1; the editor installs it, the agent sets the driver up (--monitor install).
  Releases for users are built only in GitHub Actions (.github/workflows/build.yml); this script is for local tests.

  Needs: Rust (cargo; agent\.cargo\config.toml selects x86_64-pc-windows-gnu + rust-lld), Node.js + npm,
  .NET 10 SDK, JDK 17+ and Android SDK (ANDROID_HOME, or C:\Android\Sdk), NSIS 3 (makensis).

  The APK is the *release* build type (ports 8765/8766 like the installed agent). Without
  ANDROID_KEYSTORE_FILE / ANDROID_KEYSTORE_PASS / ANDROID_KEY_ALIAS it is signed with the debug key.

.PARAMETER Test
  Also run checks: cargo test, npm run lint, npm test, dotnet test, launcher JVM tests (gradlew testReleaseUnitTest);
  for the camera module, when its parts exist: cargo test in vcam\ and gradlew :camera:testReleaseUnitTest.

.PARAMETER Clean
  Reinstall panel node_modules (npm ci) even if they exist.

.PARAMETER AgentTarget
  Rust target triple for the agent. Empty = the default from agent\.cargo\config.toml (gnu, local builds);
  CI passes x86_64-pc-windows-msvc.
#>
[CmdletBinding()]
param(
    [switch]$Test,
    [switch]$Clean,
    [string]$AgentTarget = ''
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = $PSScriptRoot
$dist = Join-Path $root 'dist'
$stage = Join-Path $dist 'stage'
$sw = [Diagnostics.Stopwatch]::StartNew()

function Step([string]$name) {
    Write-Host ''
    Write-Host ("==> {0}  [{1:mm\:ss}]" -f $name, $sw.Elapsed) -ForegroundColor Cyan
}

# Runs a native command and stops the build on a non-zero exit code.
function Run([string]$exe, [string[]]$argList, [string]$dir = $root) {
    Push-Location $dir
    try {
        & $exe @argList
        if ($LASTEXITCODE -ne 0) { throw "$exe $($argList -join ' ') failed with exit code $LASTEXITCODE" }
    } finally {
        Pop-Location
    }
}

function Find-Tool([string]$name, [string[]]$extra) {
    $cmd = Get-Command $name -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    foreach ($p in $extra) { if ($p -and (Test-Path $p)) { return $p } }
    throw "$name not found. See the requirements at the top of build.ps1."
}

# ---------------------------------------------------------------- tools and version
$cargo = Find-Tool 'cargo' @("$env:USERPROFILE\.cargo\bin\cargo.exe")
$cargoBin = Split-Path $cargo
if (-not ($env:PATH -split ';' | Where-Object { $_ -eq $cargoBin })) { $env:PATH = "$cargoBin;$env:PATH" }
$npm = Find-Tool 'npm.cmd' @("$env:ProgramFiles\nodejs\npm.cmd")
$dotnet = Find-Tool 'dotnet' @("$env:ProgramFiles\dotnet\dotnet.exe")
$makensis = Find-Tool 'makensis' @("${env:ProgramFiles(x86)}\NSIS\makensis.exe", "$env:ProgramFiles\NSIS\makensis.exe")
if (-not $env:ANDROID_HOME -and -not $env:ANDROID_SDK_ROOT -and (Test-Path 'C:\Android\Sdk')) {
    $env:ANDROID_HOME = 'C:\Android\Sdk'
}
if (-not $env:ANDROID_HOME -and -not $env:ANDROID_SDK_ROOT) { throw 'Android SDK not found: set ANDROID_HOME.' }

$version = (Select-String -Path (Join-Path $root 'agent\Cargo.toml') -Pattern '^version\s*=\s*"([^"]+)"' |
    Select-Object -First 1).Matches[0].Groups[1].Value
$gradleFile = Get-Content (Join-Path $root 'android\app\build.gradle') -Raw
$apkVersion = [regex]::Match($gradleFile, "versionName\s+'([^']+)'").Groups[1].Value
$apkCode = [int][regex]::Match($gradleFile, 'versionCode\s+(\d+)').Groups[1].Value
Write-Host "Ven4Docking $version (launcher $apkVersion, versionCode $apkCode)"

if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force $stage, (Join-Path $stage 'panel'), (Join-Path $stage 'apk') | Out-Null

# ---------------------------------------------------------------- agent
Step 'Agent (cargo build --release)'
$agentDir = Join-Path $root 'agent'
$targetArgs = if ($AgentTarget) { @('--target', $AgentTarget) } else { @() }
Run $cargo (@('build', '--release') + $targetArgs) $agentDir
$agentExe = @(
    $(if ($AgentTarget) { Join-Path $agentDir "target\$AgentTarget\release\ven4docking-agent.exe" }),
    (Join-Path $agentDir 'target\x86_64-pc-windows-gnu\release\ven4docking-agent.exe'),
    (Join-Path $agentDir 'target\release\ven4docking-agent.exe')
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $agentExe) { throw 'ven4docking-agent.exe not found after cargo build' }
Copy-Item $agentExe $stage
if ($Test) { Step 'Agent tests (cargo test)'; Run $cargo (@('test') + $targetArgs) $agentDir }

# ---------------------------------------------------------------- panel
Step 'Panel (npm run build)'
$panelDir = Join-Path $root 'panel'
if ($Clean -or -not (Test-Path (Join-Path $panelDir 'node_modules'))) { Run $npm @('ci', '--no-audit', '--no-fund') $panelDir }
Run $npm @('run', 'build') $panelDir
if ($Test) { Step 'Panel lint and tests'; Run $npm @('run', 'lint') $panelDir; Run $npm @('test') $panelDir }
Copy-Item (Join-Path $panelDir 'dist\*') (Join-Path $stage 'panel') -Recurse

# ---------------------------------------------------------------- editor
Step 'Editor (dotnet publish, self-contained win-x64)'
$editorOut = Join-Path $dist 'editor-publish'
if (Test-Path $editorOut) { Remove-Item $editorOut -Recurse -Force }
Run $dotnet @('publish', 'editor\Ven4Docking.Editor\Ven4Docking.Editor.csproj', '-c', 'Release', '-r', 'win-x64',
    '--self-contained', 'true', '-p:DebugType=none', '-p:GenerateDocumentationFile=false', '-o', $editorOut, '--nologo')
if ($Test) { Step 'Editor tests (dotnet test)'; Run $dotnet @('test', 'editor\Ven4Docking.Editor.sln', '-c', 'Release', '--nologo') }
Copy-Item (Join-Path $editorOut '*') $stage -Recurse

# ---------------------------------------------------------------- launcher APK
Step 'Launcher APK (gradlew assembleRelease)'
$androidDir = Join-Path $root 'android'
Run (Join-Path $androidDir 'gradlew.bat') @('assembleRelease', '--no-daemon', '--console=plain') $androidDir
if ($Test) { Step 'Launcher tests (gradlew testReleaseUnitTest)'; Run (Join-Path $androidDir 'gradlew.bat') @('testReleaseUnitTest', '--no-daemon', '--console=plain') $androidDir }
$apk = Join-Path $androidDir 'app\build\outputs\apk\release\app-release.apk'
if (-not (Test-Path $apk)) { throw "APK not found: $apk" }
$apkTarget = Join-Path $stage 'apk\ven4docking.apk'
Copy-Item $apk $apkTarget
$apkDist = Join-Path $dist "ven4docking-launcher-$apkVersion.apk"
Copy-Item $apk $apkDist -Force
$apkHash = (Get-FileHash $apkTarget -Algorithm SHA256).Hash.ToLowerInvariant()
$latest = [ordered]@{ version = $apkVersion; versionCode = $apkCode; url = '/apk/ven4docking.apk'; sha256 = $apkHash }
[IO.File]::WriteAllText((Join-Path $stage 'apk\latest.json'), ($latest | ConvertTo-Json -Compress), [Text.UTF8Encoding]::new($false))

# ---------------------------------------------------------------- camera module (optional: vcam DLL + phone APK)
Step 'Camera module (vcam DLL, phone APK, Ven4Docking-Camera zip)'
$cameraZip = $null
$vcamDll = $null
$vcamDir = Join-Path $root 'vcam'
if (Test-Path (Join-Path $vcamDir 'Cargo.toml')) {
    # same target rule as the agent: vcam\.cargo\config.toml (if any) picks the default, CI passes -AgentTarget
    Run $cargo (@('build', '--release') + $targetArgs) $vcamDir
    if ($Test) { Step 'Camera DLL tests (cargo test)'; Run $cargo (@('test') + $targetArgs) $vcamDir }
    $vcamDll = @(
        $(if ($AgentTarget) { Join-Path $vcamDir "target\$AgentTarget\release\ven4docking_vcam.dll" }),
        (Join-Path $vcamDir 'target\x86_64-pc-windows-gnu\release\ven4docking_vcam.dll'),
        (Join-Path $vcamDir 'target\x86_64-pc-windows-msvc\release\ven4docking_vcam.dll'),
        (Join-Path $vcamDir 'target\release\ven4docking_vcam.dll')
    ) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
    if (-not $vcamDll) { throw 'ven4docking_vcam.dll not found after cargo build in vcam\' }
} else {
    Write-Warning 'vcam\ not found: no camera DLL'
}
$cameraApk = Join-Path $androidDir 'camera\build\outputs\apk\release\camera-release.apk'
if (Test-Path (Join-Path $androidDir 'camera')) {
    Run (Join-Path $androidDir 'gradlew.bat') @(':camera:assembleRelease', '--no-daemon', '--console=plain') $androidDir
    if ($Test) {
        Step 'Camera module tests (gradlew :camera:testReleaseUnitTest)'
        Run (Join-Path $androidDir 'gradlew.bat') @(':camera:testReleaseUnitTest', '--no-daemon', '--console=plain') $androidDir
    }
    if (-not (Test-Path $cameraApk)) { throw "Camera APK not found: $cameraApk" }
} else {
    Write-Warning 'android\camera\ not found: no camera APK'
}
if ($vcamDll -and (Test-Path $cameraApk)) {
    $cameraStage = Join-Path $dist 'camera-stage'
    if (Test-Path $cameraStage) { Remove-Item $cameraStage -Recurse -Force }
    New-Item -ItemType Directory -Force $cameraStage | Out-Null
    Copy-Item $vcamDll (Join-Path $cameraStage 'ven4docking-vcam.dll')
    Copy-Item $cameraApk (Join-Path $cameraStage 'ven4docking-camera.apk')
    $files = [ordered]@{}
    foreach ($name in @('ven4docking-vcam.dll', 'ven4docking-camera.apk')) {
        $files[$name] = (Get-FileHash (Join-Path $cameraStage $name) -Algorithm SHA256).Hash.ToLowerInvariant()
    }
    # module.json: the editor checks every file against it before laying the module out (contract, spec 1.3 section 11)
    $module = [ordered]@{ id = 'camera'; version = $version; minVen4Docking = $version; files = $files }
    [IO.File]::WriteAllText((Join-Path $cameraStage 'module.json'), ($module | ConvertTo-Json -Compress -Depth 4), [Text.UTF8Encoding]::new($false))
    $cameraZip = Join-Path $dist "Ven4Docking-Camera-$version.zip"
    Remove-Item $cameraZip -ErrorAction SilentlyContinue
    Compress-Archive -Path (Join-Path $cameraStage '*') -DestinationPath $cameraZip -CompressionLevel Optimal
} else {
    Write-Warning 'Camera module package skipped: it needs both vcam\ and android\camera\.'
}

# ---------------------------------------------------------------- monitor module (optional: signed driver files)
Step 'Monitor module (Ven4Docking-Monitor zip)'
$monitorZip = $null
if (Test-Path (Join-Path $root 'monitor\vdd\MttVDD.inf')) {
    $monitorZip = & (Join-Path $root 'tools\pack-monitor.ps1') -Version $version -Root $root -Dist $dist | Select-Object -Last 1
    if (-not $monitorZip -or -not (Test-Path $monitorZip)) { throw 'Monitor module package was not made' }
} else {
    Write-Warning 'Monitor module package skipped: monitor\vdd\ not found.'
}

# ---------------------------------------------------------------- installer and zip
Step 'Installer (makensis)'
$setup = Join-Path $dist "Ven4Docking-Setup-$version.exe"
$zip = Join-Path $dist "Ven4Docking-$version.zip"
Remove-Item $setup, $zip -ErrorAction SilentlyContinue
# /WX: any NSIS warning fails the build
Run $makensis @('/V3', '/WX', "/DVERSION=$version", "/DSTAGE=$stage", "/DOUTFILE=$setup", (Join-Path $root 'installer\Ven4Docking.nsi'))

Step 'Portable zip'
Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip -CompressionLevel Optimal

$released = @($setup, $zip, $apkDist) + @($cameraZip, $monitorZip | Where-Object { $_ })
$sums = foreach ($f in $released) {
    '{0}  {1}' -f (Get-FileHash $f -Algorithm SHA256).Hash.ToLowerInvariant(), (Split-Path $f -Leaf)
}
[IO.File]::WriteAllText((Join-Path $dist 'SHA256SUMS'), (($sums -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))

Step 'Done'
foreach ($f in $released) {
    Write-Host ('{0,-40} {1,8:N1} MB' -f (Split-Path $f -Leaf), ((Get-Item $f).Length / 1MB))
}
Write-Host ('Total time {0:mm\:ss}' -f $sw.Elapsed)
