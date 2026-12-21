param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("dev", "insider")]
    [string]$Channel
)

$ErrorActionPreference = "Stop"
$workspace = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
Push-Location $workspace
$exitCode = 0
function Resolve-SharedCargoTarget([string]$WorkspacePath) {
    if ($env:CARGO_TARGET_DIR -and $env:CARGO_TARGET_DIR.Trim()) {
        return [System.IO.Path]::GetFullPath($env:CARGO_TARGET_DIR.Trim())
    }
    try {
        $commonDir = (& git -C $WorkspacePath rev-parse --git-common-dir 2>$null | Out-String).Trim()
        if ($LASTEXITCODE -eq 0 -and $commonDir) {
            $resolvedCommon = if ([System.IO.Path]::IsPathRooted($commonDir)) {
                [System.IO.Path]::GetFullPath($commonDir)
            } else {
                [System.IO.Path]::GetFullPath((Join-Path $WorkspacePath $commonDir))
            }
            $mainRoot = Split-Path -Path $resolvedCommon -Parent
            if ($mainRoot -and (Test-Path -LiteralPath $mainRoot)) {
                return (Join-Path $mainRoot "target")
            }
        }
    } catch { }
    return (Join-Path $WorkspacePath "target")
}

$target = Resolve-SharedCargoTarget $workspace
$targetLimitBytes = 8GB

function Get-DirectoryBytes([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) {
        return [int64]0
    }
    return [int64]((Get-ChildItem -LiteralPath $Path -Recurse -File -Force -ErrorAction SilentlyContinue | Measure-Object -Property Length -Sum).Sum)
}

function Test-CargoProfileDirectory([string]$Path) {
    return (Test-Path -LiteralPath (Join-Path $Path ".fingerprint")) -or (Test-Path -LiteralPath (Join-Path $Path ".cargo-lock"))
}

function Get-ProfileLastWriteUtc([string]$Path) {
    $latest = (Get-ChildItem -LiteralPath $Path -Recurse -File -Force -ErrorAction SilentlyContinue | Measure-Object -Property LastWriteTimeUtc -Maximum).Maximum
    if ($null -ne $latest) {
        return [datetime]$latest
    }
    return (Get-Item -LiteralPath $Path -Force).LastWriteTimeUtc
}

function Get-TargetProfileDirectories([string]$TargetRoot) {
    $profiles = @()
    foreach ($entry in (Get-ChildItem -LiteralPath $TargetRoot -Directory -Force -ErrorAction SilentlyContinue)) {
        if (Test-CargoProfileDirectory $entry.FullName) {
            $profiles += [PSCustomObject]@{
                Name = $entry.Name
                Path = $entry.FullName
                LastWriteUtc = Get-ProfileLastWriteUtc $entry.FullName
            }
            continue
        }
        foreach ($nested in (Get-ChildItem -LiteralPath $entry.FullName -Directory -Force -ErrorAction SilentlyContinue)) {
            if (Test-CargoProfileDirectory $nested.FullName) {
                $profiles += [PSCustomObject]@{
                    Name = (Join-Path $entry.Name $nested.Name)
                    Path = $nested.FullName
                    LastWriteUtc = Get-ProfileLastWriteUtc $nested.FullName
                }
            }
        }
    }
    return $profiles | Sort-Object LastWriteUtc, Name
}

function Clear-TargetIfOverLimit {
    if (-not (Test-Path -LiteralPath $target)) {
        return
    }

    $targetBytes = Get-DirectoryBytes $target
    if ($targetBytes -le $targetLimitBytes) {
        Write-Output ("target size {0:N2} GiB; limit 8 GiB." -f ($targetBytes / 1GB))
        return
    }

    $buildProcesses = Get-Process -Name cargo, rustc, tauri-app -ErrorAction SilentlyContinue
    if ($buildProcesses) {
        throw "target exceeds 8 GiB while a build process is running; cleanup aborted."
    }

    $targetPath = (Resolve-Path $target).Path.TrimEnd("\")
    if (-not $targetPath -or ($targetPath.Length -le 3)) {
        throw "refusing to clean invalid target path: $targetPath"
    }

    # 当前渠道对应的 profile（dev→debug，insider→release）最后清理，其余按最旧优先
    $currentProfile = if ($Channel -eq "dev") { "debug" } else { "release" }
    $profiles = @(Get-TargetProfileDirectories $targetPath | Sort-Object @{ Expression = { $_.Name -eq $currentProfile } }, LastWriteUtc, Name)
    if ($profiles.Count -eq 0) {
        Write-Output ("target exceeds 8 GiB ({0:N2} GiB), but no Cargo profile directories were found to clean." -f ($targetBytes / 1GB))
        return
    }

    foreach ($profile in $profiles) {
        if ($targetBytes -le $targetLimitBytes) {
            break
        }
        $profilePath = (Resolve-Path $profile.Path).Path.TrimEnd("\")
        if (-not $profilePath.StartsWith($targetPath + "\", [System.StringComparison]::OrdinalIgnoreCase)) {
            throw "refusing to clean a profile path outside target: $profilePath"
        }
        $profileBytes = Get-DirectoryBytes $profilePath
        Remove-Item -LiteralPath $profilePath -Recurse -Force
        $parentPath = Split-Path -Path $profilePath -Parent
        if ($parentPath -ne $targetPath -and -not (Get-ChildItem -LiteralPath $parentPath -Force -ErrorAction SilentlyContinue | Select-Object -First 1)) {
            Remove-Item -LiteralPath $parentPath -Force
        }
        $targetBytes = [Math]::Max([int64]0, $targetBytes - $profileBytes)
        Write-Output ("cleaned oldest profile '{0}' ({1:N2} GiB, last write {2:u}) before {3} build; remaining {4:N2} GiB." -f $profile.Name, ($profileBytes / 1GB), $profile.LastWriteUtc, $Channel, ($targetBytes / 1GB))
    }
}

function Stop-PackagedExecutable([string]$ExecutablePath) {
    $fullPath = [System.IO.Path]::GetFullPath($ExecutablePath)
    foreach ($process in (Get-Process -ErrorAction SilentlyContinue)) {
        try { $processPath = [System.IO.Path]::GetFullPath($process.Path) } catch { continue }
        if ([string]::Equals($processPath, $fullPath, [System.StringComparison]::OrdinalIgnoreCase)) {
            Stop-Process -Id $process.Id -Force
            if (-not $process.WaitForExit(5000)) { throw "ReadUX.exe 未退出：$fullPath" }
        }
    }
}

function Create-InsiderPackage {
    $binary = Join-Path $target "release\ReadUX.exe"
    if (-not (Test-Path -LiteralPath $binary)) { throw "发行程序缺失：$binary" }
    Stop-PackagedExecutable $binary
    & python -X utf8 "scripts\package_portable.py" --target windows-x64 --binary $binary --output "packages" --name "ReadUX-insider-portable-win64"
    if ($LASTEXITCODE -ne 0) { throw "便携包生成失败：$LASTEXITCODE" }
}

function Prepare-InstallerResources {
    $minimalPython = Join-Path $workspace "experiments\ginza-minimal\Scripts\python.exe"
    $minimalManifest = Join-Path $workspace "experiments\ginza-minimal-manifest.json"
    if (-not (Test-Path -LiteralPath $minimalPython) -or -not (Test-Path -LiteralPath $minimalManifest)) {
        & python -X utf8 "scripts\build_ginza_minimal_env.py" --source "experiments\ginza311" --output "experiments\ginza-minimal"
        if ($LASTEXITCODE -ne 0) { throw "GiNZA 环境准备失败：$LASTEXITCODE" }
    }
    & python -X utf8 "scripts\prepare_installer_resources.py"
    if ($LASTEXITCODE -ne 0) { throw "安装资源准备失败：$LASTEXITCODE" }
    & npm.cmd run verify:release-resources -- --require-generated
    if ($LASTEXITCODE -ne 0) { throw "安装资源校验失败：$LASTEXITCODE" }
}

function Show-InsiderNotification([string]$message) {
    try {
        $manager = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
        $xml = [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom.XmlDocument, ContentType = WindowsRuntime]::new()
        $xml.LoadXml("<toast><visual><binding template='ToastGeneric'><text>ReadUX Insider</text><text>$message</text></binding></visual></toast>")
        $toast = [Windows.UI.Notifications.ToastNotification, Windows.UI.Notifications, ContentType = WindowsRuntime]::new($xml)
        $manager::CreateToastNotifier('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe').Show($toast)
    } catch {
        Write-Warning "发送构建通知失败：$_"
    }
}

$exitCode = 1
$priorTargetDir = $env:CARGO_TARGET_DIR
try {
    Clear-TargetIfOverLimit

    $env:CARGO_TARGET_DIR = $target

    if ($Channel -eq "dev") {
        $env:CARGO_INCREMENTAL = "1"
        Remove-Item Env:VITE_BUILD_CHANNEL -ErrorAction SilentlyContinue
        & npm.cmd run tauri -- dev --config src-tauri/tauri.dev.conf.json
    } else {
        $env:CARGO_INCREMENTAL = "0"
        $env:VITE_BUILD_CHANNEL = "insider"
        Prepare-InstallerResources
        & npm.cmd run tauri -- build --no-bundle
        if ($LASTEXITCODE -eq 0) { Create-InsiderPackage }
    }

    $exitCode = $LASTEXITCODE
} finally {
    if ($null -ne $priorTargetDir) {
        $env:CARGO_TARGET_DIR = $priorTargetDir
    } else {
        Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
    }
    Remove-Item Env:CARGO_INCREMENTAL -ErrorAction SilentlyContinue
    Remove-Item Env:VITE_BUILD_CHANNEL -ErrorAction SilentlyContinue
    Pop-Location
    if ($Channel -eq "insider") {
        if ($exitCode -eq 0) {
            Show-InsiderNotification "构建成功，便携包已生成。"
        } else {
            Show-InsiderNotification "构建失败，请查看终端输出。"
        }
    }
}

exit $exitCode
