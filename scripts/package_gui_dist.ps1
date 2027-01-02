# package_gui_dist.ps1 —— 一键打包 GUI 独立交付产物到 dist\（GUI exe + 说明 + 字体许可 + 样例路网 → 单个 zip）
#
# 用法（在仓库任意位置执行均可）：
#   pwsh -File scripts\package_gui_dist.ps1              # cargo build GUI release → 打包 → 校验 zip
#   pwsh -File scripts\package_gui_dist.ps1 -SkipBuild   # 跳过编译，直接用现有 gui\target\release\liikesim-gui.exe
#                                                        # （打包前校验 exe 横幅版本/提交与本次一致，不一致即失败）
#
# 产物（dist\）：
#   liikesim-gui-<版本>-win64.zip         交付压缩包（内含同名根目录；含 wiki\gui-guide.md 手册与配图）
#   liikesim-gui-使用说明.md              与 zip 内同名文件一致的副本（不解压即可阅读）
#   liikesim-gui-SHA256SUMS.txt           zip / zip 内 exe / 样例路网 的 SHA256
#
# 编译前注入环境变量 LIIKESIM_RELEASE_VERSION=$Version 与 LIIKESIM_GIT_COMMIT=git HEAD，
# 使 exe 的版本横幅（--help/启动行/--bench）显示发行号与提交号（见 gui/build.rs）。
# 发行号默认读取仓库根 VERSION（与 package_dist.ps1 共用单一来源），可由 -Version 显式覆盖。
#
# 与 headless 包（scripts\package_dist.ps1）相互独立：不覆盖其 dist\使用说明.md / SHA256SUMS.txt。
# 退出码：0 成功 / 1 打包或校验失败（输入缺失、编译失败、zip 内容或哈希不符）。
param(
  [switch]$SkipBuild,
  [string]$Version = '',
  [string]$OutputDirectory
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

$root = Split-Path -Parent $PSScriptRoot
if (-not $PSBoundParameters.ContainsKey('Version')) {
  $versionFile = Join-Path $root 'VERSION'
  if (-not (Test-Path -LiteralPath $versionFile -PathType Leaf)) {
    throw "缺少发行版本文件：$versionFile"
  }
  $rawVersion = Get-Content -LiteralPath $versionFile -Raw -Encoding UTF8
  $Version = if ($null -eq $rawVersion) { '' } else { $rawVersion.Trim() }
}
if ([string]::IsNullOrWhiteSpace($Version) -or $Version -match '[\r\n]') {
  throw "Version 不能为空、纯空白或包含换行：$Version"
}
$Version = $Version.Trim()
if ($Version -notmatch '^[0-9A-Za-z][0-9A-Za-z._+-]*$') {
  throw "Version 含非法字符（只允许字母数字与 . _ + -）：$Version"
}

$dist      = Join-Path $root 'dist'
if ($OutputDirectory) { $dist = [IO.Path]::GetFullPath($OutputDirectory, $PWD.Path) }
$exeSrc    = Join-Path $root 'gui\target\release\liikesim-gui.exe'
$usageMd   = Join-Path $root 'scripts\gui_dist_usage.md'
$guideMd   = Join-Path $root 'HANDOFF.md'
$ofl       = Join-Path $root 'gui\assets\OFL.txt'
$sampleNet = Join-Path $root 'tools\golden\m4_datacapture\m4_with_dcp.xml'
$manualMd  = Join-Path $root 'wiki\gui-guide.md'
$manualSvg = Join-Path $root 'wiki\liikesim-architecture.svg'
$manualImgs = @(Get-ChildItem -LiteralPath (Join-Path $root 'wiki\gui-guide') -Filter *.jpeg | Sort-Object Name)
$pkgName   = "liikesim-gui-$Version-win64"

$files = @(
  @{ Src = $exeSrc;    Dest = 'liikesim-gui.exe' },
  @{ Src = $usageMd;   Dest = '使用说明.md' },
  @{ Src = $guideMd;   Dest = '后来者指南.md' },
  @{ Src = $ofl;       Dest = 'licenses\OFL.txt' },
  @{ Src = $sampleNet; Dest = 'sample\m4_with_dcp.xml' },
  @{ Src = $manualMd;  Dest = 'wiki\gui-guide.md' },
  @{ Src = $manualSvg; Dest = 'wiki\liikesim-architecture.svg' }
) + @($manualImgs | ForEach-Object { @{ Src = $_.FullName; Dest = "wiki\gui-guide\$($_.Name)" } })

function Get-ZipEntrySha256 {
  param([System.IO.Compression.ZipArchiveEntry]$Entry)
  $sha = [Security.Cryptography.SHA256]::Create()
  $stream = $Entry.Open()
  try {
    return ([BitConverter]::ToString($sha.ComputeHash($stream))).Replace('-', '').ToLowerInvariant()
  } finally {
    $stream.Dispose()
    $sha.Dispose()
  }
}

# ---- 0. 构建标识：编译前算好发行号与 git 提交号（注入 GUI 编译环境 → 横幅显示）----
$commit = (& git -C $root rev-parse HEAD 2>$null | Select-Object -First 1)
if (-not $commit) { $commit = '(未知：无 git 信息)' }
# 编译期只注入合法哈希；无 git 信息时 GUI 横幅显示 unknown（BUILD_INFO 仍保留说明性文案）。
$buildCommit = if ($commit -match '^[0-9a-fA-F]{7,40}$') { $commit } else { 'unknown' }

# ---- 1. 编译 GUI release（默认执行）----
if (-not $SkipBuild) {
  Write-Host "[1/5] cargo build --manifest-path gui/Cargo.toml --release --locked ..."
  $prevRelease = $env:LIIKESIM_RELEASE_VERSION
  $prevCommit  = $env:LIIKESIM_GIT_COMMIT
  $env:LIIKESIM_RELEASE_VERSION = $Version
  $env:LIIKESIM_GIT_COMMIT      = $buildCommit
  Push-Location $root
  try {
    & cargo build --manifest-path gui/Cargo.toml --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build --manifest-path gui/Cargo.toml --release --locked 失败（exit $LASTEXITCODE）" }
  } finally {
    Pop-Location
    $env:LIIKESIM_RELEASE_VERSION = $prevRelease
    $env:LIIKESIM_GIT_COMMIT      = $prevCommit
  }
} else {
  Write-Host "[1/5] 跳过编译（-SkipBuild）"
}

foreach ($f in $files) {
  if (-not (Test-Path -LiteralPath $f.Src -PathType Leaf)) { throw "缺少打包输入: $($f.Src)" }
}

# 验证 exe 烘焙的版本横幅与本次 BUILD_INFO 期望一致；-SkipBuild 复用旧 exe 时防静默失配。
# 该 exe 是 Windows GUI 子系统程序：PowerShell 的赋值捕获（$o = & exe）与 > 文件重定向拿不到它的
# 输出，必须走管道显式捕获（Out-String 会等待进程并收集 stdout/stderr），退出码仍由 $LASTEXITCODE 读。
$bannerText = (& $exeSrc --help 2>&1 | Out-String)
$bannerExit = $LASTEXITCODE
$banner = @($bannerText -split "`r?`n" | Where-Object { $_.Trim() -ne '' })[0]
if ($bannerExit -ne 0) { throw "读取 exe 版本横幅失败（exit $bannerExit）：$banner" }
$bannerPattern = '^liikesim-gui 发行版 ' + [regex]::Escape($Version) + ' / crate \S+ / commit ' + [regex]::Escape($buildCommit) + '$'
if ("$banner" -notmatch $bannerPattern) {
  throw "exe 版本横幅与本次版本/提交不一致：$banner；期望 发行版 $Version / commit $buildCommit（-SkipBuild 时请先用匹配的版本/提交重新构建）"
}
Write-Host "  版本横幅校验通过：$banner"

New-Item -ItemType Directory -Force -Path $dist | Out-Null

# ---- 2. 暂存到临时目录（不污染工作区）----
Write-Host "[2/5] 暂存 $pkgName ..."
$stage = Join-Path ([IO.Path]::GetTempPath()) ("liikesim-gui-dist-" + [guid]::NewGuid().ToString('N'))
$pkgDir = Join-Path $stage $pkgName
try {
  New-Item -ItemType Directory -Force -Path $pkgDir | Out-Null
  foreach ($f in $files) {
    $dest = Join-Path $pkgDir $f.Dest
    New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dest) | Out-Null
    Copy-Item -LiteralPath $f.Src -Destination $dest
  }

  # BUILD_INFO.txt（版本、构建、exe 与样例路网哈希）
  $exeInfo = Get-Item -LiteralPath (Join-Path $pkgDir 'liikesim-gui.exe')
  $exeSha = (Get-FileHash -LiteralPath $exeInfo.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
  $sampleInfo = Get-Item -LiteralPath (Join-Path $pkgDir 'sample\m4_with_dcp.xml')
  $sampleSha = (Get-FileHash -LiteralPath $sampleInfo.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
  $dirty = (& git -C $root status --porcelain --untracked-files=no 2>$null)
  $state = if ($dirty) { '工作区已跟踪文件有未提交改动' } else { '干净' }
  $rustc = (& rustc -V 2>$null | Select-Object -First 1)
  $info = @(
    'liikesim-gui 交付包'
    "版本: $Version"
    '平台: windows-x64 (x86_64-pc-windows-msvc)'
    "打包时间(本地): $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss zzz')"
    "git commit: $commit（$state）"
    "rustc: $rustc"
    "liikesim-gui.exe: $($exeInfo.Length) bytes"
    "liikesim-gui.exe SHA256: $exeSha"
    "sample/m4_with_dcp.xml: $($sampleInfo.Length) bytes"
    "sample/m4_with_dcp.xml SHA256: $sampleSha"
  ) -join "`r`n"
  Set-Content -LiteralPath (Join-Path $pkgDir 'BUILD_INFO.txt') -Value $info -Encoding utf8

  # 包内 SHA256SUMS.txt（列出除自身外全部文件）
  $lines = Get-ChildItem -LiteralPath $pkgDir -Recurse -File |
    Where-Object { $_.Name -ne 'SHA256SUMS.txt' } |
    Sort-Object FullName |
    ForEach-Object {
      $rel = $_.FullName.Substring($pkgDir.Length + 1).Replace('\', '/')
      "$((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant())  $rel"
    }
  $lines = @($lines)
  Set-Content -LiteralPath (Join-Path $pkgDir 'SHA256SUMS.txt') -Value $lines -Encoding utf8
  $expectedCount = $lines.Count + 1   # + SHA256SUMS.txt 自身

  # ---- 3. 压缩为单个 zip（UTF-8 文件名，保证中文条目可读）----
  Write-Host "[3/5] 压缩 zip ..."
  $zip = Join-Path $dist ($pkgName + '.zip')
  if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }   # 本脚本自己的产物，覆盖
  [System.IO.Compression.ZipFile]::CreateFromDirectory(
    $pkgDir, $zip, [System.IO.Compression.CompressionLevel]::Optimal, $true, [Text.Encoding]::UTF8)

  # ---- 4. 校验 zip 内容、清单与哈希 ----
  Write-Host "[4/5] 校验 zip ..."
  $required = @(
    "$pkgName/liikesim-gui.exe",
    "$pkgName/使用说明.md",
    "$pkgName/后来者指南.md",
    "$pkgName/licenses/OFL.txt",
    "$pkgName/sample/m4_with_dcp.xml",
    "$pkgName/wiki/gui-guide.md",
    "$pkgName/wiki/liikesim-architecture.svg",
    "$pkgName/wiki/gui-guide/start.jpeg",
    "$pkgName/BUILD_INFO.txt",
    "$pkgName/SHA256SUMS.txt"
  )
  $z = [System.IO.Compression.ZipFile]::OpenRead($zip)
  try {
    $entries = @($z.Entries)
    if ($entries.Count -ne $expectedCount) {
      throw "zip 条目数不符：期望 $expectedCount，实际 $($entries.Count)"
    }
    $names = @($entries | ForEach-Object { $_.FullName })
    foreach ($req in $required) {
      if ($names -notcontains $req) { throw "zip 内缺少必需条目: $req" }
    }
    $exeEntry = $entries | Where-Object { $_.FullName -eq "$pkgName/liikesim-gui.exe" }
    if ((Get-ZipEntrySha256 $exeEntry) -ne $exeSha) {
      throw "zip 内 liikesim-gui.exe 的 SHA256 与源文件不一致"
    }
    $sampleEntry = $entries | Where-Object { $_.FullName -eq "$pkgName/sample/m4_with_dcp.xml" }
    if ((Get-ZipEntrySha256 $sampleEntry) -ne $sampleSha) {
      throw "zip 内 sample/m4_with_dcp.xml 的 SHA256 与源文件不一致"
    }

    # SHA256SUMS.txt 必须覆盖除自身外全部条目，且逐条核对 zip 内实际哈希
    $sumRel = @()
    foreach ($line in $lines) {
      if ($line -notmatch '^([0-9a-f]{64})  (.+)$') { throw "SHA256SUMS 行格式错误: $line" }
      $expectedHash = $Matches[1]
      $rel = $Matches[2]
      $sumRel += $rel
      $entryName = "$pkgName/$rel"
      $entry = $entries | Where-Object { $_.FullName -eq $entryName }
      if (-not $entry) { throw "SHA256SUMS 引用的条目不存在于 zip: $rel" }
      $actualHash = Get-ZipEntrySha256 $entry
      if ($actualHash -ne $expectedHash) { throw "zip 内条目哈希不符: $rel（期望 $expectedHash，实际 $actualHash）" }
    }
    $actualRel = @($entries |
      Where-Object { $_.FullName -ne "$pkgName/SHA256SUMS.txt" } |
      ForEach-Object { $_.FullName.Substring($pkgName.Length + 1) } |
      Sort-Object)
    $diff = Compare-Object @($sumRel | Sort-Object) $actualRel
    if ($diff) { throw "SHA256SUMS 覆盖文件清单与 zip 条目不一致：$($diff | Out-String)" }
  } finally { $z.Dispose() }

  # dist/ 附带副本（不覆盖 headless 的 使用说明.md / SHA256SUMS.txt）
  Copy-Item -LiteralPath $usageMd -Destination (Join-Path $dist 'liikesim-gui-使用说明.md') -Force
  $zipSha = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
  $sumText = @(
    "zip:  $zipSha  $([IO.Path]::GetFileName($zip)) ($([math]::Round((Get-Item -LiteralPath $zip).Length / 1MB, 2)) MB)"
    "exe:  $exeSha  $pkgName/liikesim-gui.exe (zip 内)"
    "net:  $sampleSha  $pkgName/sample/m4_with_dcp.xml (zip 内)"
  ) -join "`r`n"
  Set-Content -LiteralPath (Join-Path $dist 'liikesim-gui-SHA256SUMS.txt') -Value $sumText -Encoding utf8

  Write-Host "[5/5] 完成：$zip"
  Write-Host "  zip: $zipSha"
  Write-Host "  exe: $exeSha ($($exeInfo.Length) bytes)"
  Write-Host "  条目数: $expectedCount（已校验条目清单、exe/样例哈希与 SHA256SUMS）"
} finally {
  if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
}
