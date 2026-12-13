# Tests the installer's move out of an old folder (installer/rico.iss),
# without touching the Rico installed on this PC: both installers are built
# with test names (their own AppId, folders and shortcuts).
#
#   1. an "old" installation in ...\Programs\RicoInstallTestOld, with the
#      desktop shortcut and a shortcut pinned to the taskbar;
#   2. the new installer over it, as an update;
#   3. checks: the program in ...\Programs\RicoInstallTest, the old folder
#      gone, the uninstall entry and every shortcut pointing to the new one;
#   4. everything uninstalled and removed.
#
# Needs target\release\rico.exe and rico-tui.exe (scripts\ci-local.ps1
# builds them) and Inno Setup 6 (ISCC.exe), as the local CI.
#
#   powershell -ExecutionPolicy Bypass -File scripts\test-installer.ps1
# Ends with "INSTALLER TEST: OK" or "INSTALLER TEST: FAILED".

$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)

$guid = '0E7D3C51-6A2B-4F19-8C4E-7A1B2C3D4E5F'
$old = 'RicoInstallTestOld'
$new = 'RicoInstallTest'
$link = 'RicoInstallTest'
$programs = Join-Path $env:LOCALAPPDATA 'Programs'
$oldDir = Join-Path $programs $old
$newDir = Join-Path $programs $new
$key = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{$guid}_is1"
$pinned = Join-Path $env:APPDATA "Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\$link.lnk"
$desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) "$link.lnk"
$menu = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\$link\$link.lnk"
$work = Join-Path $env:TEMP 'rico-installer-test'

# Where the local CI looks for it, then the PATH (scoop, winget).
$iscc = @(
    (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
    (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
    (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { $iscc = (Get-Command ISCC -ErrorAction SilentlyContinue).Source }
if (-not $iscc) { Write-Host 'Inno Setup 6 not found'; Write-Host 'INSTALLER TEST: FAILED'; exit 1 }
foreach ($f in 'rico.exe', 'rico-tui.exe') {
    if (-not (Test-Path "target\release\$f")) {
        Write-Host "target\release\$f missing: build first"; Write-Host 'INSTALLER TEST: FAILED'; exit 1
    }
}

$shell = New-Object -ComObject WScript.Shell
function Target($lnk) { if (Test-Path $lnk) { $shell.CreateShortcut($lnk).TargetPath } else { '' } }

$failures = @()
function Check($ok, $what) {
    if ($ok) { Write-Host "  ok    $what" } else { Write-Host "  FAIL  $what"; $script:failures += $what }
}

function Cleanup {
    $location = (Get-ItemProperty $key -ErrorAction SilentlyContinue).InstallLocation
    foreach ($dir in @($location, $newDir, $oldDir)) {
        if ($dir -and (Test-Path (Join-Path $dir 'unins000.exe'))) {
            Start-Process (Join-Path $dir 'unins000.exe') -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -Wait
            Start-Sleep 2
        }
    }
    foreach ($path in @($pinned, $desktop, $oldDir, $newDir, (Split-Path $menu), $work)) {
        if (Test-Path $path) { Remove-Item -Recurse -Force $path -ErrorAction SilentlyContinue }
    }
    if (Test-Path $key) { Remove-Item $key -Force -ErrorAction SilentlyContinue }
}

Cleanup
New-Item -ItemType Directory -Force $work | Out-Null
try {
    Write-Host '==> build the two installers'
    $common = @("/DAppGuid=$guid", "/DLinkName=$link", "/O$work", 'installer\rico.iss')
    & $iscc /Q '/DAppVersion=0.0.1' "/DAppDirName=$old" '/DOldDirName=none' '/Fold' @common
    if ($LASTEXITCODE -ne 0) { throw 'old installer not built' }
    & $iscc /Q '/DAppVersion=0.0.2' "/DAppDirName=$new" "/DOldDirName=$old" '/Fnew' @common
    if ($LASTEXITCODE -ne 0) { throw 'new installer not built' }

    Write-Host '==> the old installation'
    $silent = '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER'
    Start-Process (Join-Path $work 'old.exe') -ArgumentList ($silent + '/TASKS=desktopicon' + "/LOG=$work\old.log") -Wait
    Check (Test-Path "$oldDir\rico.exe") "installed in $oldDir"
    # Pinned to the taskbar by hand: a copy of the desktop shortcut.
    New-Item -ItemType Directory -Force (Split-Path $pinned) | Out-Null
    Copy-Item $desktop $pinned
    Check ((Target $pinned) -eq "$oldDir\rico.exe") 'taskbar shortcut on the old folder'

    Write-Host '==> the new installer over it'
    Start-Process (Join-Path $work 'new.exe') -ArgumentList ($silent + "/LOG=$work\new.log") -Wait
    Check (Test-Path "$newDir\rico.exe") "installed in $newDir"
    Check (Test-Path "$newDir\unins000.exe") 'its uninstaller there'
    Check (-not (Test-Path $oldDir)) "$oldDir removed"
    $location = (Get-ItemProperty $key -ErrorAction SilentlyContinue).InstallLocation
    Check ($location -and ($location.TrimEnd('\') -eq $newDir)) 'uninstall entry on the new folder'
    Check ((Target $desktop) -eq "$newDir\rico.exe") 'desktop shortcut on the new folder'
    Check ((Target $pinned) -eq "$newDir\rico.exe") 'taskbar shortcut on the new folder'
    Check ((Target $menu) -eq "$newDir\rico.exe") 'Start menu shortcut on the new folder'

    Write-Host '==> an update in the new folder leaves the taskbar shortcut alone'
    $before = (Get-Item $pinned).LastWriteTimeUtc
    Start-Sleep 2
    Start-Process (Join-Path $work 'new.exe') -ArgumentList ($silent + "/LOG=$work\again.log") -Wait
    Check ((Get-Item $pinned).LastWriteTimeUtc -eq $before) 'taskbar shortcut not rewritten'
    Check (Test-Path "$newDir\rico.exe") 'still installed'

    Write-Host '==> a file that is not ours keeps the old folder'
    Cleanup
    New-Item -ItemType Directory -Force $work | Out-Null
    & $iscc /Q '/DAppVersion=0.0.1' "/DAppDirName=$old" '/DOldDirName=none' '/Fold' @common
    & $iscc /Q '/DAppVersion=0.0.2' "/DAppDirName=$new" "/DOldDirName=$old" '/Fnew' @common
    Start-Process (Join-Path $work 'old.exe') -ArgumentList ($silent + "/LOG=$work\old2.log") -Wait
    Set-Content "$oldDir\notes.txt" 'not a program file'
    Start-Process (Join-Path $work 'new.exe') -ArgumentList ($silent + "/LOG=$work\new2.log") -Wait
    Check (Test-Path "$oldDir\notes.txt") 'the other file kept'
    Check (-not (Test-Path "$oldDir\rico.exe")) 'the old program removed'
    Check (Test-Path "$newDir\rico.exe") 'installed in the new folder'
} catch {
    $failures += "$_"
    Write-Host "  FAIL  $_"
} finally {
    Cleanup
}

if ($failures.Count -eq 0) { Write-Host 'INSTALLER TEST: OK' } else { Write-Host 'INSTALLER TEST: FAILED'; exit 1 }
