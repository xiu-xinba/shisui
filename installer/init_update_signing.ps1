param(
    [switch]$Force
)

$ErrorActionPreference = "Stop"

$root = Split-Path -Parent $PSScriptRoot
$keyDir = Join-Path $env:USERPROFILE ".shisui"
$keyPath = Join-Path $keyDir "update-signing-key.pem"
$pubDer = Join-Path $keyDir "update-signing-key.pub.der"
$pubHexPath = Join-Path $root "src-tauri\update_signing_pub.hex"

if ((Test-Path -LiteralPath $keyPath) -and -not $Force) {
    throw "私钥已存在，拒绝覆盖：$keyPath。如确需轮换，请显式使用 -Force。"
}

$openssl = Get-Command openssl.exe -ErrorAction SilentlyContinue
if (-not $openssl) {
    throw "未找到 openssl.exe。请先安装 OpenSSL，并把其所在目录加入 PATH（例如 Git for Windows 的 usr\bin）。"
}

New-Item -ItemType Directory -Force -Path $keyDir | Out-Null
$me = [Security.Principal.WindowsIdentity]::GetCurrent().Name
& icacls.exe $keyDir /inheritance:r /grant:r "$($me):(OI)(CI)(F)" | Out-Null
if ($LASTEXITCODE -ne 0) {
    throw "收紧私钥目录 ACL 失败：$keyDir"
}
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $pubHexPath) | Out-Null

$nonce = [guid]::NewGuid().ToString("N")
$tmpKey = Join-Path $keyDir ".update-signing-key.$nonce.tmp.pem"
$tmpDer = Join-Path $keyDir ".update-signing-key.$nonce.tmp.der"
$tmpHex = Join-Path (Split-Path -Parent $pubHexPath) ".update_signing_pub.$nonce.tmp.hex"
try {
    & $openssl.Source genpkey -algorithm ED25519 -out $tmpKey
    if ($LASTEXITCODE -ne 0) {
        throw "生成 Ed25519 私钥失败（openssl exit $LASTEXITCODE）"
    }
    & icacls.exe $tmpKey /inheritance:r /grant:r "$($me):(F)" | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "收紧私钥 ACL 失败：$tmpKey"
    }

    & $openssl.Source pkey -in $tmpKey -pubout -outform DER -out $tmpDer
    if ($LASTEXITCODE -ne 0) {
        throw "导出 Ed25519 公钥失败（openssl exit $LASTEXITCODE）"
    }

    $der = [IO.File]::ReadAllBytes($tmpDer)
    if ($der.Length -eq 32) {
        $raw = $der
    } elseif ($der.Length -eq 44) {
        $raw = $der[($der.Length - 32)..($der.Length - 1)]
    } else {
        throw "Ed25519 SPKI DER 长度异常：$($der.Length) 字节（预期 44 或 32）"
    }

    $hex = -join ($raw | ForEach-Object { $_.ToString("x2") })
    if ($hex -notmatch '^[0-9a-f]{64}$') {
        throw "生成的公钥不是 64 位小写十六进制"
    }

    $utf8 = New-Object System.Text.UTF8Encoding($false)
    [IO.File]::WriteAllText($tmpHex, $hex + [Environment]::NewLine, $utf8)

    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        $fingerprint = -join ($sha.ComputeHash($raw) | ForEach-Object { $_.ToString("x2") })
    } finally {
        $sha.Dispose()
    }

    # 全部校验通过后再替换目标文件，避免 -Force 中途失败导致旧私钥丢失。
    if (Test-Path -LiteralPath $keyPath -PathType Leaf) {
        [IO.File]::Replace($tmpKey, $keyPath, [NullString]::Value)
    } else {
        Move-Item -LiteralPath $tmpKey -Destination $keyPath
    }
    if (Test-Path -LiteralPath $pubDer -PathType Leaf) {
        [IO.File]::Replace($tmpDer, $pubDer, [NullString]::Value)
    } else {
        Move-Item -LiteralPath $tmpDer -Destination $pubDer
    }
    if (Test-Path -LiteralPath $pubHexPath -PathType Leaf) {
        [IO.File]::Replace($tmpHex, $pubHexPath, [NullString]::Value)
    } else {
        Move-Item -LiteralPath $tmpHex -Destination $pubHexPath
    }
} catch {
    foreach ($t in @($tmpKey, $tmpDer, $tmpHex)) {
        if (Test-Path -LiteralPath $t) { Remove-Item -LiteralPath $t -Force -ErrorAction SilentlyContinue }
    }
    throw
}

Write-Output "PRIVATE_KEY=$keyPath"
Write-Output "PUBLIC_KEY_HEX=$hex"
Write-Output "PUBLIC_KEY_SHA256=$fingerprint"
Write-Output "PUBLIC_KEY_FILE=$pubHexPath"
