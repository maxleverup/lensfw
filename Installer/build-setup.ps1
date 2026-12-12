# D:\Codex Project\QuickLensTranslate\Installer\build-setup.ps1 — PowerShell / Slim LZMA Setup.exe builder
$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$csproj = Join-Path $root "QuickLensTranslate.csproj"
$releaseDir = Join-Path $root "bin\Release\net8.0-windows"
$csc = "C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
$setupCs = Join-Path $PSScriptRoot "QuickLensSetup.cs"
$lzmaCs = Join-Path $PSScriptRoot "LzmaDecoder.cs"
$manifest = Join-Path $PSScriptRoot "setup.manifest"
$icon = Join-Path $root "Assets\app.ico"
$outExe = Join-Path $root "QuickLensTranslate-Setup.exe"
$rootShortcut = Join-Path $root "QuickLensTranslate.lnk"

if (-not (Test-Path -LiteralPath $csc)) {
  throw "C# compiler not found at $csc"
}

Write-Host "Building QuickLensTranslate (Release)..."
Push-Location $root
try {
  dotnet build $csproj -c Release --no-incremental
  if ($LASTEXITCODE -ne 0) {
    exit $LASTEXITCODE
  }
} finally {
  Pop-Location
}

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("qlt-lzma-build-" + [Guid]::NewGuid().ToString("N").Substring(0, 8))
$payloadLzma = Join-Path $tempRoot "payload.lzma"

try {
  New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null

  $pyScript = @'
import json, lzma, os, struct, sys

rel_dir, out_path = sys.argv[1], sys.argv[2]
static_files = [
    "QuickLensTranslate.exe",
    "QuickLensTranslate.dll",
    "QuickLensTranslate.runtimeconfig.json",
    "QuickLensTrigger.exe",
    "Microsoft.Web.WebView2.Core.dll",
    r"runtimes\win-x64\native\WebView2Loader.dll",
]

items = []
for f in static_files:
    full = os.path.join(rel_dir, f)
    if not os.path.isfile(full):
        raise FileNotFoundError(f"Missing required artifact: {full}")
    with open(full, "rb") as fp:
        items.append((f.replace("\\", "/"), fp.read()))

deps_path = os.path.join(rel_dir, "QuickLensTranslate.deps.json")
with open(deps_path, "r", encoding="utf-8") as fp:
    deps = json.load(fp)

targets = deps.get("targets", {}).get(".NETCoreApp,Version=v8.0", {})
app_deps = targets.get("QuickLensTranslate/1.0.0", {}).get("dependencies", {})
for unused_dep in ("Microsoft.Web.WebView2.WinForms", "Microsoft.Web.WebView2.Wpf"):
    app_deps.pop(unused_dep, None)
for unused_pkg in ("Microsoft.Web.WebView2.WinForms/1.0.2903.40", "Microsoft.Web.WebView2.Wpf/1.0.2903.40"):
    targets.pop(unused_pkg, None)
    deps.get("libraries", {}).pop(unused_pkg, None)

deps_bytes = json.dumps(deps, separators=(",", ":")).encode("utf-8")
items.append(("QuickLensTranslate.deps.json", deps_bytes))

buf = bytearray(struct.pack("<I", len(items)))
for rel_name, data in items:
    nb = rel_name.encode("utf-8")
    buf += struct.pack("<II", len(nb), len(data)) + nb + data

compressed = lzma.compress(bytes(buf), format=lzma.FORMAT_ALONE, preset=9)
with open(out_path, "wb") as fp:
    fp.write(compressed)

print(f"PACKED_FILES={len(items)} SOLID_RAW={len(buf)} SOLID_LZMA={len(compressed)}")
'@

  $pyFile = Join-Path $tempRoot "pack_lzma.py"
  Set-Content -LiteralPath $pyFile -Value $pyScript -Encoding UTF8
  python $pyFile $releaseDir $payloadLzma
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

  # Refresh root shortcut so IconLocation points to QuickLensTranslate.exe,0
  $shell = New-Object -ComObject WScript.Shell
  try {
    $lnk = $shell.CreateShortcut($rootShortcut)
    $lnk.TargetPath = (Join-Path $releaseDir "QuickLensTrigger.exe")
    $lnk.WorkingDirectory = $releaseDir
    $lnk.IconLocation = ((Join-Path $releaseDir "QuickLensTranslate.exe") + ",0")
    $lnk.Description = "QuickLensTranslate (Click to Snip & Translate)"
    $lnk.Save()
    [void][System.Runtime.InteropServices.Marshal]::FinalReleaseComObject($lnk)
  } finally {
    [void][System.Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell)
  }

  $item = Get-Item -LiteralPath $outExe
  $hash = (Get-FileHash -LiteralPath $outExe -Algorithm SHA256).Hash
  Write-Host ("SETUP_EXE={0} SIZE={1} KB={2:N1} SHA256={3}" -f $item.FullName, $item.Length, ($item.Length / 1024), $hash)
} finally {
  if (Test-Path -LiteralPath $tempRoot) {
    Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
  }
}
