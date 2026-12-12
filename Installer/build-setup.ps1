# D:\Codex Project\QuickLensTranslate\Installer\build-setup.ps1 — lensFW Native Rust LZMA Setup.exe & Portable ZIP builder
$ErrorActionPreference = "Stop"

$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$root = Split-Path -Parent $PSScriptRoot
$rustDir = Join-Path $root "rust"
$releaseDir = Join-Path $rustDir "target\release"
$mainExe = Join-Path $releaseDir "lensFW.exe"
$csc = "C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
$setupCs = Join-Path $PSScriptRoot "LensFwSetup.cs"
$lzmaCs = Join-Path $PSScriptRoot "LzmaDecoder.cs"
$manifest = Join-Path $PSScriptRoot "setup.manifest"
$icon = Join-Path $root "Assets\app.ico"
$outExe = Join-Path $root "lensFW-Setup.exe"
$outZip = Join-Path $root "lensFW-Portable.zip"
$rootShortcut = Join-Path $root "lensFW.lnk"

if (-not (Test-Path -LiteralPath $csc)) {
  throw "C# compiler not found at $csc"
}

Write-Host "Building lensFW Rust binary (Release)..."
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

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("lensfw-lzma-build-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
$payloadLzma = Join-Path $tempRoot "payload.lzma"

try {
  New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null

  $pyScript = @'
import lzma, os, struct, sys, zipfile

rel_dir, out_lzma, out_zip = sys.argv[1], sys.argv[2], sys.argv[3]
exe_name = "lensFW.exe"
full = os.path.join(rel_dir, exe_name)
if not os.path.isfile(full):
    raise FileNotFoundError(f"Missing required artifact: {full}")

with open(full, "rb") as fp:
    data = fp.read()

nb = exe_name.encode("utf-8")
buf = bytearray(struct.pack("<III", 1, len(nb), len(data)) + nb + data)

kMaskToAllowedStatus = (True, True, True, False, True, False, False, False)
kMaskToBitNumber = (0, 1, 2, 2, 3, 3, 3, 3)

def bcj_x86(arr: bytearray, encoding: bool) -> bytearray:
    mask = 0
    prev_pos = -5
    pos = 0
    limit = len(arr) - 5
    while pos <= limit:
        b = arr[pos]
        if b != 0xE8 and b != 0xE9:
            pos += 1
            continue
        offset = pos - prev_pos
        if (offset & ~3) != 0:
            mask = 0
        else:
            mask = (mask << (offset - 1)) & 7
            if mask != 0:
                b_idx = arr[pos + 4 - kMaskToBitNumber[mask]]
                if not kMaskToAllowedStatus[mask] or b_idx == 0 or b_idx == 0xFF:
                    prev_pos = pos
                    mask = ((mask << 1) + 1) & 7
                    pos += 1
                    continue
        prev_pos = pos
        b4 = arr[pos + 4]
        if b4 == 0 or b4 == 0xFF:
            src = arr[pos+1] | (arr[pos+2] << 8) | (arr[pos+3] << 16) | (b4 << 24)
            while True:
                if encoding:
                    dest = (src + pos + 5) & 0xFFFFFFFF
                else:
                    dest = (src - (pos + 5)) & 0xFFFFFFFF
                if mask == 0:
                    break
                index = kMaskToBitNumber[mask] * 8
                chk = (dest >> (24 - index)) & 0xFF
                if chk != 0 and chk != 0xFF:
                    break
                src = dest ^ ((1 << (32 - index)) - 1)
            arr[pos+1] = dest & 0xFF
            arr[pos+2] = (dest >> 8) & 0xFF
            arr[pos+3] = (dest >> 16) & 0xFF
            arr[pos+4] = 0xFF if ((dest >> 24) & 1) else 0x00
            pos += 5
        else:
            mask = ((mask << 1) + 1) & 7
            pos += 1
    return arr

raw_snapshot = bytes(buf)
encoded = bcj_x86(buf, True)
if bytes(bcj_x86(bytearray(encoded), False)) != raw_snapshot:
    raise RuntimeError("BCJ x86 round-trip self-test failed")

compressed = lzma.compress(bytes(encoded), format=lzma.FORMAT_ALONE, preset=9)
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

  Write-Host "Compiling lensFW-Setup.exe..."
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
    $lnk.Description = "lensFW (lens For Windows) — Click to Snip & Translate"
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
