# 陶音：在 Windows 上编译，生成 陶音-Windows\陶音.exe
# 用法：双击 build.bat，或在 PowerShell 里运行  .\build.ps1
# 这个脚本不安装任何东西，也不需要管理员权限，只会在本文件夹里生成文件。
$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
try { [Console]::OutputEncoding = [Text.Encoding]::UTF8 } catch {}

function Stop-With([string]$text) {
    Write-Host ''
    Write-Host $text -ForegroundColor Yellow
    exit 1
}

# 1. 检查需要的工具，缺了就说明怎么装，然后退出
$cargoBin = Join-Path $env:USERPROFILE '.cargo\bin'
if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -and (Test-Path -LiteralPath $cargoBin)) {
    $env:PATH = "$cargoBin;$env:PATH"
}
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Stop-With '缺少 Rust。请按 https://www.rust-lang.org/zh-CN/tools/install 的说明安装，再运行一次。'
}
$info = (& rustc -vV) -join "`n"
if ($info -match 'release: (\d+)\.(\d+)') {
    if ([int]$Matches[1] -eq 1 -and [int]$Matches[2] -lt 95) {
        Stop-With "Rust 版本太旧（现在是 1.$($Matches[2])，需要 1.95 或更新）。请先运行：rustup update stable"
    }
}
if ($info -match 'host: \S*-msvc') {
    # Rust 在 Windows 上要借用微软的链接器
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    $tools = $null
    if (Test-Path -LiteralPath $vswhere) {
        $tools = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if (-not $tools) {
            $tools = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.ARM64 -property installationPath
        }
    }
    if (-not $tools) {
        Stop-With "缺少微软的 C++ 生成工具。请从 https://visualstudio.microsoft.com/zh-hans/visual-cpp-build-tools/ 下载，`n安装时勾选“使用 C++ 的桌面开发”，再运行一次。"
    }
}

# 2. 编译。第一次会从 crates.io 下载依赖的源码，需要联网
Write-Host '开始编译，第一次要等几分钟……'
$ErrorActionPreference = 'Continue'   # cargo 的进度写在错误输出里，不能当成出错
& cargo build --release --locked --target-dir target -p taoyin --features custom-protocol
$code = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
if ($code -ne 0) {
    Stop-With '编译没有成功。请把上面最后二十行左右发给 Claude。原来做好的陶音.exe 没有动。'
}

# 3. 放到单独的文件夹里
$out = Join-Path $PSScriptRoot '陶音-Windows'
New-Item -ItemType Directory -Force -Path $out | Out-Null
try {
    Copy-Item -LiteralPath 'target\release\taoyin.exe' -Destination (Join-Path $out '陶音.exe') -Force
    # 用 GNU 工具链编译时才有这个文件，要和程序放在一起
    if (Test-Path -LiteralPath 'target\release\WebView2Loader.dll') {
        Copy-Item -LiteralPath 'target\release\WebView2Loader.dll' -Destination $out -Force
    }
} catch {
    Stop-With '新版编译好了，但旧的陶音正开着，换不掉。请先关掉陶音，再运行一次（这次会很快）。'
}

# 4. 界面要用系统自带的 WebView2，Windows 11 都有，少数 Windows 10 没有
$id = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
$found = @(
    "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$id",
    "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$id",
    "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$id"
) | Where-Object { Test-Path -LiteralPath $_ }
if (-not $found) {
    Write-Host '这台电脑好像没有 WebView2，打开后可能是空白的。可以从 https://developer.microsoft.com/zh-cn/microsoft-edge/webview2/ 安装“常青版”。' -ForegroundColor Yellow
}

Write-Host ''
Write-Host "做好了：$out\陶音.exe" -ForegroundColor Green
Write-Host '双击就能打开；想放到桌面，右键它，选“发送到 → 桌面快捷方式”。'
