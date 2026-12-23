# 歐非手帳發佈腳本：建置、簽章、產生更新資訊檔（latest.json）、列出要上傳的檔案。
#
# 預設只演練：在本機建置與簽章，產出放在 luck-ledger\release\<版本>\，不連 GitHub。
# 加上 -Upload 才會用 gh 建立「草稿」Release 並上傳；草稿要在 GitHub 上檢查後手動發佈，
# 發佈前 latest.json 不會被程式讀到（releases/latest 只看已發佈的版本）。
#
# 簽章私鑰與密碼只從 Windows 認證管理員讀（一般認證，目標名稱 LuckLedger_Release，內容為
# {"privateKey":...,"password":...} 的 JSON），只放進這個程序的環境變數，結束時清除；不寫檔、不印出。
#
# 建置時會用 --remap-path-prefix 把使用者資料夾、cargo、rustup、工作區與建置輸出的路徑換成中性名稱
# （Rust 的 panic 位置會把原始碼路徑編進 exe），並保留原本的 RUSTFLAGS／CARGO_ENCODED_RUSTFLAGS。
# 建置後檢查單一執行檔與安裝檔（用 7-Zip 解開後逐檔檢查）是否還含有目前的使用者名稱或使用者資料夾路徑，
# 有就中止。
#
# 用法（PowerShell 7）：
#   .\scripts\release.ps1 -NotesFile notes.txt                       # 演練
#   .\scripts\release.ps1 -NotesFile notes.txt -SkipBuild            # 用現有建置結果重新簽章
#   .\scripts\release.ps1 -NotesFile notes.txt -Upload               # 建立草稿 Release 並上傳
# -Upload 之前要先用 scripts\public-branch.ps1 更新 public 分支，並推到公開儲存庫（遠端 public-repo）；
# Release 的標籤會打在 public 分支的提交上。origin 是私人的開發儲存庫，不用來發佈。
param(
  [string]$NotesFile,
  [string]$TargetDir = $env:CARGO_TARGET_DIR,
  [switch]$SkipBuild,
  [switch]$Upload
)
$ErrorActionPreference = 'Stop'
$repo = 'ynyrworks/luck-ledger'
$app = Split-Path -Parent $PSScriptRoot
$conf = Get-Content -Raw (Join-Path $app 'src-tauri\tauri.conf.json') | ConvertFrom-Json
$ver = $conf.version
if ($ver -notmatch '^\d+\.\d+\.\d+$') { throw "版本號格式不對：$ver" }
if (-not $TargetDir) { $TargetDir = Join-Path $app 'src-tauri\target' }
$TargetDir = [IO.Path]::GetFullPath($TargetDir)
$notes = if ($NotesFile) { (Get-Content -Raw $NotesFile).Trim() } else { '' }
if (-not $notes) { throw '請用 -NotesFile 提供更新內容（會顯示在程式的更新提示裡）' }
$sevenZip = @((Get-Command 7z -ErrorAction SilentlyContinue).Source, (Join-Path $env:ProgramFiles '7-Zip\7z.exe')) |
  Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $sevenZip) { throw '找不到 7-Zip（7z.exe），無法解開安裝檔做路徑檢查' }

# ── 路徑改寫 ──
# rustc 遇到多個 --remap-path-prefix 時以「最後一個符合的」為準，所以範圍大的放前面。
function Get-RemapFlags {
  $home_ = [Environment]::GetFolderPath('UserProfile')
  $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $home_ '.cargo' }
  $rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $home_ '.rustup' }
  # 往上找 .git（不解析 git 的輸出，避免中文路徑被錯誤的字碼頁弄亂）
  $root = $app
  while ($root -and -not (Test-Path (Join-Path $root '.git'))) { $root = Split-Path -Parent $root }
  if (-not $root) { throw '找不到 git 工作區根目錄' }
  $pairs = @(
    @($home_, '/home'),
    @($cargoHome, '/cargo'),
    @($rustupHome, '/rustup'),
    @($root, '/src'),
    @($TargetDir, '/target')
  )
  foreach ($p in $pairs) {
    $full = [IO.Path]::GetFullPath($p[0]).TrimEnd('\', '/')
    # 反斜線與正斜線兩種寫法都加，rustc 只做字串前綴比對
    foreach ($v in @($full, ($full -replace '\\', '/')) | Select-Object -Unique) {
      "--remap-path-prefix=$v=$($p[1])"
    }
  }
}

# ── 檢查檔案裡有沒有使用者名稱或使用者資料夾路徑 ──
function Get-LeakPatterns {
  $home_ = [IO.Path]::GetFullPath([Environment]::GetFolderPath('UserProfile')).TrimEnd('\')
  $list = [Collections.Generic.List[object]]::new()
  $list.Add(@{ label = '使用者資料夾路徑（反斜線）'; text = $home_ })
  $list.Add(@{ label = '使用者資料夾路徑（正斜線）'; text = ($home_ -replace '\\', '/') })
  $list.Add(@{ label = '使用者資料夾路徑（跳脫的雙反斜線）'; text = ($home_ -replace '\\', '\\') })
  $user = $env:USERNAME
  if ($user -and $user.Length -ge 4) { $list.Add(@{ label = '使用者名稱'; text = $user }) }
  elseif ($user) { Write-Warning '使用者名稱少於 4 個字元，只檢查使用者資料夾路徑（避免誤判）' }
  $latin1 = [Text.Encoding]::Latin1
  foreach ($p in $list) {
    # 以 Latin1 把位元組一對一轉成字元來比對；UTF-8 與 UTF-16LE 各一種
    $p.ascii = $latin1.GetString([Text.Encoding]::UTF8.GetBytes($p.text))
    $p.utf16 = $latin1.GetString([Text.Encoding]::Unicode.GetBytes($p.text))
  }
  $list
}
function Test-NoLeak([string]$file, $patterns) {
  $s = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes($file))
  $found = @()
  foreach ($p in $patterns) {
    foreach ($kind in @('ascii', 'utf16')) {
      $n = 0; $i = 0
      while (($i = $s.IndexOf($p[$kind], $i, [StringComparison]::OrdinalIgnoreCase)) -ge 0) { $n++; $i += $p[$kind].Length }
      if ($n) { $found += "$($p.label) $(if ($kind -eq 'ascii') { 'ASCII/UTF-8' } else { 'UTF-16' }) $n 處" }
    }
  }
  $found
}
function Assert-NoLeak([string[]]$files, [string]$what) {
  $patterns = Get-LeakPatterns
  $bad = @()
  foreach ($f in $files) {
    $hits = Test-NoLeak $f $patterns
    if ($hits) { $bad += "  $f：" + ($hits -join '；') }
  }
  if ($bad) { throw "$what 仍含有建置電腦的使用者名稱或路徑，已中止：`n$($bad -join "`n")" }
  Write-Output "路徑檢查通過：$what（$($files.Count) 個檔案）"
}

# ── 從認證管理員讀簽章金鑰 ──
if (-not ('LLRelCred' -as [type])) {
  Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class LLRelCred {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct CREDENTIAL { public int Flags; public int Type; public string TargetName; public string Comment;
    public System.Runtime.InteropServices.ComTypes.FILETIME LastWritten; public int CredentialBlobSize; public IntPtr CredentialBlob;
    public int Persist; public int AttributeCount; public IntPtr Attributes; public string TargetAlias; public string UserName; }
  [DllImport("advapi32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern bool CredRead(string t, int type, int f, out IntPtr c);
  [DllImport("advapi32.dll")] static extern void CredFree(IntPtr p);
  public static byte[] Read(string target) {
    IntPtr p; if (!CredRead(target, 1, 0, out p)) return null;
    try { var c = (CREDENTIAL)Marshal.PtrToStructure(p, typeof(CREDENTIAL)); var b = new byte[c.CredentialBlobSize]; Marshal.Copy(c.CredentialBlob, b, 0, b.Length); return b; }
    finally { CredFree(p); }
  }
}
'@
}
$blob = [LLRelCred]::Read('LuckLedger_Release')
if (-not $blob) { throw 'Windows 認證管理員裡找不到 LuckLedger_Release，無法簽章' }
$cred = [Text.Encoding]::UTF8.GetString($blob) | ConvertFrom-Json
[Array]::Clear($blob, 0, $blob.Length)

$out = Join-Path $app "release\$ver"
New-Item -ItemType Directory -Force $out | Out-Null
$setupName = "LuckLedger_${ver}_x64-setup.exe"
$portableName = "LuckLedger_${ver}_x64_portable.exe"
$savedFlags = @{ RUSTFLAGS = $env:RUSTFLAGS; CARGO_ENCODED_RUSTFLAGS = $env:CARGO_ENCODED_RUSTFLAGS }
try {
  $env:TAURI_SIGNING_PRIVATE_KEY = $cred.privateKey
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = $cred.password
  $cred = $null
  Push-Location $app
  try {
    if (-not $SkipBuild) {
      $env:CARGO_TARGET_DIR = $TargetDir
      # 保留原本的旗標：cargo 會優先用 CARGO_ENCODED_RUSTFLAGS（以 0x1F 分隔），其次 RUSTFLAGS（以空白分隔）。
      # 這裡一律改用 CARGO_ENCODED_RUSTFLAGS，路徑含空白也不會被拆開。
      $base = if ($env:CARGO_ENCODED_RUSTFLAGS) { $env:CARGO_ENCODED_RUSTFLAGS -split [char]0x1f }
              elseif ($env:RUSTFLAGS) { $env:RUSTFLAGS -split '\s+' | Where-Object { $_ } }
              else { @() }
      $env:CARGO_ENCODED_RUSTFLAGS = (@($base) + @(Get-RemapFlags)) -join [char]0x1f
      Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
      Write-Output "建置 $ver（CARGO_TARGET_DIR=$TargetDir，原始碼路徑改寫為中性名稱）…"
      & pnpm tauri build
      if ($LASTEXITCODE) { throw '建置失敗' }
    }
    $builtExe = Join-Path $TargetDir 'release\LuckLedger.exe'
    $builtSetup = Join-Path $TargetDir "release\bundle\nsis\LuckLedger_${ver}_x64-setup.exe"

    # 簽章前先檢查：主程式（未壓縮）、安裝檔本身，以及安裝檔解開後的每個檔案
    $scan = Join-Path $out '_scan'
    if (Test-Path $scan) { Remove-Item -Recurse -Force $scan }
    New-Item -ItemType Directory -Force $scan | Out-Null
    try {
      & $sevenZip x -y "-o$scan" $builtSetup *> $null
      if ($LASTEXITCODE) { throw '7-Zip 解不開安裝檔' }
      $inner = Get-ChildItem -Recurse -File $scan
      if (-not ($inner | Where-Object Name -eq 'LuckLedger.exe')) { throw '安裝檔裡找不到 LuckLedger.exe' }
      Assert-NoLeak @($builtExe) '主程式（單一執行檔）'
      Assert-NoLeak (@($builtSetup) + @($inner.FullName)) '安裝檔與解開後的檔案'
    } finally { Remove-Item -Recurse -Force $scan -ErrorAction SilentlyContinue }

    Copy-Item $builtSetup (Join-Path $out $setupName) -Force
    Copy-Item $builtExe (Join-Path $out $portableName) -Force
    foreach ($f in @($setupName, $portableName)) {
      Write-Output "簽章 $f…"
      & pnpm -s tauri signer sign --app-version $ver (Join-Path $out $f) *> $null
      if ($LASTEXITCODE -or -not (Test-Path (Join-Path $out "$f.sig"))) { throw "簽章失敗：$f" }
    }
  } finally { Pop-Location }
} finally {
  Remove-Item Env:TAURI_SIGNING_PRIVATE_KEY, Env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD -ErrorAction SilentlyContinue
  foreach ($k in $savedFlags.Keys) {
    if ($null -eq $savedFlags[$k]) { Remove-Item "Env:$k" -ErrorAction SilentlyContinue }
    else { Set-Item "Env:$k" $savedFlags[$k] }
  }
}

# ── 更新資訊檔 ──
$base = "https://github.com/$repo/releases/download/v$ver"
$latest = [ordered]@{
  version   = $ver
  notes     = $notes
  pub_date  = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
  platforms = [ordered]@{
    'windows-x86_64'          = [ordered]@{ url = "$base/$setupName"; signature = (Get-Content -Raw (Join-Path $out "$setupName.sig")).Trim() }
    'windows-x86_64-portable' = [ordered]@{ url = "$base/$portableName"; signature = (Get-Content -Raw (Join-Path $out "$portableName.sig")).Trim() }
  }
}
$latest | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8NoBOM (Join-Path $out 'latest.json')

$files = @($setupName, $portableName, 'latest.json') | ForEach-Object { Join-Path $out $_ }
Write-Output ''
Write-Output "要上傳到 v$ver 的檔案（$out）："
foreach ($f in $files) {
  $h = (Get-FileHash -Algorithm SHA256 $f).Hash.ToLower()
  Write-Output ("  {0,-40} {1,10:N0} 位元組  SHA-256 {2}" -f (Split-Path -Leaf $f), (Get-Item $f).Length, $h)
}

if (-not $Upload) {
  Write-Output ''
  Write-Output '演練完成，沒有上傳。確認無誤後加上 -Upload 建立草稿 Release。'
  exit 0
}
if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { throw '找不到 gh（GitHub CLI）' }

# 標籤要打在 public 分支（乾淨歷史）的提交上，而且那個提交必須已經推上 GitHub
$publicSha = (& git -C $app rev-parse --verify --quiet 'refs/heads/public').Trim()
if (-not $publicSha) { throw '本機沒有 public 分支。請先執行 scripts\public-branch.ps1 建立，並推上 GitHub。' }
# 查公開儲存庫的遠端（public-repo），並確認它真的指向 $repo，避免查到私人的開發儲存庫
$remote = 'public-repo'
$remoteUrl = (& git -C $app remote get-url $remote 2>$null)
if ($LASTEXITCODE -or -not $remoteUrl) { throw "找不到遠端 $remote。請先執行：git remote add $remote https://github.com/$repo.git" }
if ($remoteUrl.Trim() -notmatch "github\.com[:/]$([regex]::Escape($repo))(\.git)?$") { throw "遠端 $remote 指向 $remoteUrl，不是 $repo，已中止。" }
$remoteLine = (& git -C $app ls-remote $remote 'refs/heads/public') | Select-Object -First 1
if ($LASTEXITCODE) { throw "無法讀取 $remote 的分支清單（網路或權限問題），已中止。" }
$remoteSha = if ($remoteLine) { ($remoteLine -split '\s+')[0] } else { '' }
if ($remoteSha -ne $publicSha) {
  $why = if ($remoteSha) { "GitHub 上的 public 是 $remoteSha，本機是 $publicSha" } else { 'GitHub 上還沒有 public 分支' }
  throw "public 分支還沒推上 GitHub（$why）。請先 git push public-repo public，確認後再執行 -Upload；否則標籤會打到別的提交上。"
}

$nf = Join-Path $out 'notes.md'
Set-Content -Encoding utf8NoBOM $nf $notes
& gh release create "v$ver" @files --repo $repo --target $publicSha --title "歐非手帳 $ver" --notes-file $nf --draft
if ($LASTEXITCODE) { throw '建立 Release 失敗' }
Write-Output "已建立草稿 Release v$ver（標籤指向 public 的 $publicSha）。到 GitHub 檢查後再按「Publish」，程式才會看到這個版本。"
