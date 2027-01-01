# Instalador de ReaderFast (Rust) para Windows x64. No requiere administrador.
$ErrorActionPreference = "Stop"

$Repo = "LUISFTEC/readerfast"
$InstallDir = Join-Path $env:LOCALAPPDATA "Programs\ReaderFast"
$DataDir = Join-Path $env:LOCALAPPDATA "LUISFTEC\ReaderFast\data"
$VoicesDir = Join-Path $DataDir "voices"
$ScriptDir = if ($PSScriptRoot) { $PSScriptRoot } else { (Get-Location).Path }

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
New-Item -ItemType Directory -Force -Path $VoicesDir | Out-Null

$LocalExe = Join-Path $ScriptDir "readerfast.exe"
if (Test-Path $LocalExe) {
    Write-Host "Instalando ReaderFast desde la carpeta local..." -ForegroundColor Cyan
    Copy-Item -Force $LocalExe (Join-Path $InstallDir "readerfast.exe")
    $LocalPiper = Join-Path $ScriptDir "piper"
    if (Test-Path $LocalPiper) {
        $TargetPiper = Join-Path $InstallDir "piper"
        if (Test-Path $TargetPiper) { Remove-Item -Recurse -Force $TargetPiper }
        Copy-Item -Recurse -Force $LocalPiper $TargetPiper
    }
    $LocalIcon = Join-Path $ScriptDir "icon.ico"
    if (Test-Path $LocalIcon) {
        Copy-Item -Force $LocalIcon (Join-Path $InstallDir "icon.ico")
    }
} else {
    Write-Host "Descargando última versión de ReaderFast para Windows desde GitHub..." -ForegroundColor Cyan
    $Release = Invoke-RestMethod -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{"User-Agent"="ReaderFast-Installer"}
    $Asset = $Release.assets | Where-Object { $_.name -like "*windows-x86_64.zip" } | Select-Object -First 1
    if (-not $Asset) {
        throw "No se encontró el paquete windows-x86_64.zip en GitHub Releases."
    }
    $TmpZip = Join-Path $env:TEMP "readerfast-windows.zip"
    $TmpExtract = Join-Path $env:TEMP "readerfast-extract"
    if (Test-Path $TmpExtract) { Remove-Item -Recurse -Force $TmpExtract }
    Invoke-WebRequest -Uri $Asset.browser_download_url -OutFile $TmpZip
    Expand-Archive -Path $TmpZip -DestinationPath $TmpExtract -Force

    $FoundExe = Get-ChildItem -Path $TmpExtract -Recurse -Filter "readerfast.exe" | Select-Object -First 1
    if (-not $FoundExe) { throw "No se encontró readerfast.exe dentro del zip." }
    $BundleDir = $FoundExe.DirectoryName
    Copy-Item -Force (Join-Path $BundleDir "readerfast.exe") (Join-Path $InstallDir "readerfast.exe")
    if (Test-Path (Join-Path $BundleDir "piper")) {
        $TargetPiper = Join-Path $InstallDir "piper"
        if (Test-Path $TargetPiper) { Remove-Item -Recurse -Force $TargetPiper }
        Copy-Item -Recurse -Force (Join-Path $BundleDir "piper") $TargetPiper
    }
    if (Test-Path (Join-Path $BundleDir "icon.ico")) {
        Copy-Item -Force (Join-Path $BundleDir "icon.ico") (Join-Path $InstallDir "icon.ico")
    }
    Remove-Item -Force $TmpZip -ErrorAction SilentlyContinue
    Remove-Item -Recurse -Force $TmpExtract -ErrorAction SilentlyContinue
}

# Descargar voz española por defecto si no existe
$Voice = "es_MX-claude-high"
$VoiceBase = "https://huggingface.co/rhasspy/piper-voices/resolve/main/es/es_MX/claude/high"
$OnnxPath = Join-Path $VoicesDir "$Voice.onnx"
$JsonPath = Join-Path $VoicesDir "$Voice.onnx.json"
if (-not (Test-Path $OnnxPath)) {
    Write-Host "Descargando voz en español ($Voice)..." -ForegroundColor Cyan
    Invoke-WebRequest -Uri "$VoiceBase/$Voice.onnx.json" -OutFile $JsonPath
    Invoke-WebRequest -Uri "$VoiceBase/$Voice.onnx" -OutFile $OnnxPath
}

# Crear accesos directos en Menú Inicio y Escritorio
$WshShell = New-Object -ComObject WScript.Shell
$ExePath = Join-Path $InstallDir "readerfast.exe"
$IconPath = Join-Path $InstallDir "icon.ico"

$StartMenuDir = Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs"
$DesktopDir = [Environment]::GetFolderPath("Desktop")

foreach ($LinkPath in @((Join-Path $StartMenuDir "ReaderFast.lnk"), (Join-Path $DesktopDir "ReaderFast.lnk"))) {
    $Shortcut = $WshShell.CreateShortcut($LinkPath)
    $Shortcut.TargetPath = $ExePath
    $Shortcut.WorkingDirectory = $InstallDir
    $Shortcut.Description = "ReaderFast — Lector ultrarrápido de voz"
    if (Test-Path $IconPath) { $Shortcut.IconLocation = $IconPath }
    $Shortcut.Save()
}

Write-Host ""
Write-Host "ReaderFast instalado correctamente en: $InstallDir" -ForegroundColor Green
Write-Host "Ya puedes abrir ReaderFast desde el Escritorio o el Menú Inicio." -ForegroundColor Green
