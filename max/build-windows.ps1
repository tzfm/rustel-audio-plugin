# Run with PowerShell 7 on a Windows x64 machine with VS C++ tools and LLVM.
# Build in a separate Cargo directory so the Max DLL never replaces a VST3.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($PSVersionTable.PSVersion -lt [version]'7.4' -or !$IsWindows -or
    [System.Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') {
    throw 'Use native x64 PowerShell 7.4 or later on Windows.'
}
Set-Location (Join-Path $PSScriptRoot '..')
$gitRoot = Split-Path (Split-Path (Get-Command git.exe).Source)
$bash = Join-Path $gitRoot 'bin/bash.exe'
if (!(Test-Path $bash)) { throw 'Install Git for Windows with Git Bash.' }
& $bash -c 'export PATH=/usr/bin:$PATH; sh prepare.sh && sh max/external/sdk.sh'
node --test max/device/test.mjs

if ($env:VSCMD_ARG_TGT_ARCH -ne 'x64') {
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (!$vs) { throw 'Install the Visual Studio x64 C++ build tools.' }
    & "$vs\Common7\Tools\Launch-VsDevShell.ps1" -Arch amd64 -HostArch amd64 -SkipAutomaticLocation
}
$clang = (Get-Command clang-cl.exe -ErrorAction SilentlyContinue).Source
if (!$clang) { $clang = "$env:VCINSTALLDIR\Tools\Llvm\x64\bin\clang-cl.exe" }
if (!(Test-Path $clang)) { throw 'Install LLVM with clang-cl or the Visual Studio Clang tools.' }

$out = 'target/ableton-live/windows'
$mx = 'target/max-sdk-base/c74support/max-includes'
$msp = 'target/max-sdk-base/c74support/msp-includes'
New-Item -Force -ItemType Directory $out | Out-Null
$c = @('/nologo', '/MD', '/O2', '/utf-8', '/TC', '/clang:-std=c11')
$cpp = @('/nologo', '/MD', '/O2', '/utf-8', '/std:c++17', '/EHsc', '/DUNICODE', '/D_UNICODE')
$ui = @('user32.lib', 'gdi32.lib', 'comctl32.lib', 'ole32.lib', 'uuid.lib')
& $clang @c /c /DMAXAPI_USE_MSCRT /DWIN_VERSION /D_USE_MATH_DEFINES "/I$mx" "/I$msp" max/external/host.c "/Fo$out/host.obj"
& $clang @cpp /c max/external/panel-win.cpp "/Fo$out/panel.obj"
& $clang @cpp max/external/test-panel-win.cpp "/Fo$out/test-panel.obj" "/Fe$out/test-panel.exe" /link "$out/panel.obj" @ui
& "$out/test-panel.exe"

# Let rustc link both variants so Windows native library dependencies and
# import libraries follow the pinned engine. Only the device needs Max.
$env:CL = '/DNDEBUG'
$env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$HOME=deps", "--remap-path-prefix=$PWD=.") -join [char]31
$build = @('rustc', '--locked', '--profile', 'local', '--target-dir', "$out/cargo", '--lib', '--', '--cfg', 'rustel_max')
$lib = "$out/cargo/local/rustel_plugin.dll"
cargo @build
& $clang @c max/external/test.c "/Fo$out/test.obj" "/Fe$out/cargo/local/test.exe" /link "$lib.lib"
$env:RUSTEL_CONFIG_DIR = Join-Path $PWD "$out/test-config"
& "$out/cargo/local/test.exe"

$objects = @("$out/host.obj", "$out/panel.obj", "$mx/x64/MaxAPI.lib", "$msp/x64/MaxAudio.lib") + $ui
$link = foreach ($item in $objects) { "-Clink-arg=$item" }
cargo @build @link
$exports = dumpbin.exe /nologo /exports $lib
if (!($exports -match '\s+ext_main\s*$') -or ($exports -match '\s+GetPluginFactory\s*$')) {
    throw 'Expected the Max external entry point.'
}
dumpbin.exe /nologo /dependents $lib

$stage = Join-Path $out ([guid]::NewGuid().ToString())
$project = "$stage/rustel Live Project"
$zip = Join-Path $PWD "$out/rustel-Live-windows-x64.zip"
try {
    New-Item -ItemType Directory "$project/Ableton Project Info", "$project/Notices" | Out-Null
    node max/device/build.mjs "$project/Devices" windows-x64
    Copy-Item $lib "$project/Devices/rustel.player~.mxe64"
    Copy-Item 'max/example/rustel Example.als', 'max/INSTALL.md' $project
    Copy-Item LICENSE, .rustel/NOTICE.md, licenses/nice-plug.txt "$project/Notices"
    Copy-Item target/max-sdk-base/LICENSE.md "$project/Notices/max-sdk-license.md"
    [IO.Compression.ZipFile]::CreateFromDirectory((Resolve-Path $stage).Path, "$stage.zip")
    Move-Item -Force "$stage.zip" $zip
} finally {
    Remove-Item -Recurse -Force -LiteralPath $stage
}
Write-Output $zip
