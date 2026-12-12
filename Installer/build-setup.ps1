# D:\Codex Project\QuickLensTranslate\Installer\build-setup.ps1 — Native Rust LZMA Setup.exe & Portable ZIP builder
$ErrorActionPreference = "Stop"

$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$root = Split-Path -Parent $PSScriptRoot
$rustDir = Join-Path $root "rust"
$releaseDir = Join-Path $rustDir "target\release"
$mainExe = Join-Path $releaseDir "QuickLensTranslate.exe"
$csc = "C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
$setupCs = Join-Path $PSScriptRoot "QuickLensSetup.cs"
$lzmaCs = Join-Path $PSScriptRoot "LzmaDecoder.cs"
$manifest = Join-Path $PSScriptRoot "setup.manifest"
$icon = Join-Path $root "Assets\app.ico"
$outExe = Join-Path $root "QuickLensTranslate-Setup.exe"
$outZip = Join-Path $root "QuickLensTranslate-Portable.zip"
$rootShortcut = Join-Path $root "QuickLensTranslate.lnk"

if (-not (Test-Path -LiteralPath $csc)) {
  throw "C# compiler not found at $csc"
}

Write-Host "Building QuickLensTranslate Rust binary (Release)..."
Push-Location $rustDir
try {
  cargo build --release --offline
  if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
  }
} finally {
  Pop-Location
}

if (-not (Test-Path -LiteralPath $mainExe)) {
  throw "Expected Release binary not found at $mainExe"
}

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("qlt-lzma-build-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
$payloadLzma = Join-Path $tempRoot "payload.lzma"

try {
  New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null

  $pyScript = @'
import lzma, os, struct, sys, zipfile

rel_dir, out_lzma, out_zip = sys.argv[1], sys.argv[2], sys.argv[3]
exe_name = "QuickLensTranslate.exe"
full = os.path.join(rel_dir, exe_name)
if not os.path.isfile(full):
    raise FileNotFoundError(f"Missing required artifact: {full}")

with open(full, "rb") as fp:
    data = fp.read()

nb = exe_name.encode("utf-8")
buf = struct.pack("<III", 1, len(nb), len(data)) + nb + data

compressed = lzma.compress(buf, format=lzma.FORMAT_ALONE, preset=9)
with open(out_lzma, "wb") as fp:
    fp.write(compressed)

tmp_zip = out_zip + ".tmp"
with zipfile.ZipFile(tmp_zip, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
    zf.write(full, arcname=exe_name)
os.replace(tmp_zip, out_zip)

print(f"PACKED_FILES=1 EXE_RAW={len(data)} SOLID_LZMA={len(compressed)} PORTABLE_ZIP={os.path.getsize(out_zip)}")
'@

  $pyFile = Join-Path $tempRoot "pack_release.py"
  Set-Content -LiteralPath $pyFile -Value $pyScript -Encoding UTF8
  python $pyFile $releaseDir $payloadLzma $outZip
  if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
  }

  if (Test-Path -LiteralPath $outExe) {
    Remove-Item -LiteralPath $outExe -Force
  }

  Write-Host "Compiling QuickLensTranslate-Setup.exe..."
  & $csc `
    "/nologo" `
    "/optimize+" `
    "/platform:x64" `
    "/target:winexe" `
    "/win32icon:$icon" `
    "/win32manifest:$manifest" `
    "/resource:$payloadLzma,payload.lzma" `
    "/r:System.Windows.Forms.dll" `
    "/r:System.Drawing.dll" `
    "/out:$outExe" `
    $setupCs $lzmaCs

  if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
  }

  $shell = New-Object -ComObject WScript.Shell
  try {
    $lnk = $shell.CreateShortcut($rootShortcut)
    $lnk.TargetPath = $mainExe
    $lnk.WorkingDirectory = $releaseDir
    $lnk.IconLocation = ($mainExe + ",0")
    $lnk.Description = "QuickLensTranslate (Click to Snip & Translate)"
    $lnk.Save()
    [void][System.Runtime.InteropServices.Marshal]::FinalReleaseComObject($lnk)
  } finally {
    [void][System.Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell)
  }

  foreach ($p in @($mainExe, $outExe, $outZip)) {
    $item = Get-Item -LiteralPath $p
    $hash = (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash
    Write-Host ("ARTIFACT={0} SIZE={1} KB={2:N1} SHA256={3}" -f $item.FullName, $item.Length, ($item.Length / 1024), $hash)
  }
} finally {
  if (Test-Path -LiteralPath $tempRoot) {
    Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
  }
}
