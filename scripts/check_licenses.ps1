#requires -Version 5.1
<#
.SYNOPSIS
    检查 THIRD_PARTY_NOTICES.md 与 licenses/ 随包许可证正文完整性（CI 与本地 test.ps1 共用）。
#>
[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$noticesPath = Join-Path $repoRoot "THIRD_PARTY_NOTICES.md"
if (-not (Test-Path -LiteralPath $noticesPath -PathType Leaf)) {
    throw "Missing THIRD_PARTY_NOTICES.md"
}
$notices = Get-Content -LiteralPath $noticesPath -Raw -Encoding UTF8

$required = @(
    "ONNX-Runtime-ThirdPartyNotices.txt",
    "MPL-2.0.txt",
    "Zlib.txt",
    "MIT.txt",
    "BSD-3-Clause.txt",
    "APACHE-2.0.txt",
    "ECharts-LICENSE-5.5.1.txt",
    "ECharts-NOTICE.txt",
    "ECharts-LICENSE-d3.txt",
    "zrender-LICENSE-5.6.0.txt",
    "ONNX-Runtime-LICENSE.txt"
)

foreach ($name in $required) {
    $path = Join-Path $repoRoot (Join-Path "licenses" $name)
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "Missing license file: $path"
    }
    if ((Get-Item -LiteralPath $path).Length -le 0) {
        throw "Empty license file: $path"
    }
    if (-not $notices.Contains($name)) {
        throw "THIRD_PARTY_NOTICES.md does not reference: $name"
    }
}

$contentChecks = @{
    "licenses\ECharts-LICENSE-5.5.1.txt" = @("Apache License", "Version 2.0")
    "licenses\ECharts-NOTICE.txt" = @("Apache ECharts", "Copyright 2017-2024")
    "licenses\ECharts-LICENSE-d3.txt" = @("Mike Bostock", "Redistribution and use in source and binary forms")
    "licenses\zrender-LICENSE-5.6.0.txt" = @("BSD 3-Clause", "Baidu Inc.")
}

foreach ($entry in $contentChecks.GetEnumerator()) {
    $full = Join-Path $repoRoot $entry.Key
    $text = Get-Content -LiteralPath $full -Raw -Encoding UTF8
    foreach ($needle in $entry.Value) {
        if (-not $text.Contains($needle)) {
            throw "许可证正文缺少关键行：$($entry.Key) 需要 '$needle'"
        }
    }
}

Write-Output "LICENSE_COMPLETENESS_OK"
