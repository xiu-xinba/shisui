# 更新清单签名（Ed25519）

本项目的「一键更新」不依赖远程更新服务器，也不要求代码签名证书。更新清单 `latest.json` 使用离线 Ed25519 私钥签名，应用内置对应公钥；只有验签通过的清单才会被当作可安装更新。

## 为什么 SHA-256 不够

SHA-256 只能证明「文件内容与清单里记录的一致」，不能证明「清单是谁写的」。能写入 `%APPDATA%\ashare-quant\updates` 的人可以同时替换安装包和清单，并重新计算 SHA-256。Ed25519 签名把清单绑定到只有发布者持有的私钥，篡改任一字段都会导致验签失败。

## 密钥与公钥

| 文件 | 位置 | 说明 |
| --- | --- | --- |
| 私钥 | `%USERPROFILE%\.shisui\update-signing-key.pem` | 只在本机保存，绝不提交、上传、打印或写入日志/报告 |
| 公钥 DER | `%USERPROFILE%\.shisui\update-signing-key.pub.der` | 由私钥导出，便于核对；不是应用输入 |
| 内置公钥 | `src-tauri/update_signing_pub.hex` | 64 位小写十六进制（32 字节原始公钥），编译进应用 |

- 私钥文件的 ACL 由初始化脚本收紧到当前 Windows 用户；不要复制到仓库、网盘同步目录或聊天工具。
- 请把私钥离线备份到受控介质。丢失私钥后，已发布的应用无法验证新私钥签出的清单，只能走密钥轮换流程。
- `.gitignore` 已包含 `update-signing-key.pem` 和 `*.update-key.pem`，但忽略规则不是权限控制，仍应确认私钥从未进入版本库。

## 一次性生成

需要 `openssl.exe` 在 PATH 中（例如 Git for Windows 的 `usr\bin`）：

```powershell
powershell -ExecutionPolicy Bypass -File installer/init_update_signing.ps1
```

脚本会：

1. 生成 Ed25519 私钥；
2. 导出公钥 DER，取最后 32 字节写成 `src-tauri/update_signing_pub.hex`；
3. 收紧私钥 ACL；
4. 输出私钥路径、公钥 hex、公钥 SHA-256 指纹和公钥文件路径。

私钥已存在时脚本会拒绝覆盖。只有明确要轮换密钥时才使用 `-Force`；覆盖后旧应用将无法验证新私钥的签名，必须先完成过渡发布。

## 发布签名

先构建安装包，再执行：

```powershell
powershell -ExecutionPolicy Bypass -File installer/publish_update.ps1 -Notes "更新说明"
```

默认读取 `dist\Shisui-Setup-<version>.exe`，默认写入 `%APPDATA%\ashare-quant\updates`。也可用 `-DistDir`、`-UpdatesDir`、`-KeyPath` 指定其他位置。

签名内容是对以下 UTF-8 字节串的原始 Ed25519 签名，字段之间是单个换行符，`notes` 之后没有额外换行：

```text
shisui-update-v1
<version>
<file>
<sha256>
<notes>
```

`latest.json` 的字段为 `version`、`file`、`sha256`、`notes`、`signature`；`signature` 是 64 字节签名的 128 位小写十六进制。

发布脚本在写出清单前会：

- 由私钥导出公钥，与 `src-tauri/update_signing_pub.hex` 逐字节比较；不一致直接拒绝发布；
- 用导出的公钥对刚生成的签名做一次自检；失败直接拒绝发布；
- 复制安装包、设置 Medium 完整性标签、写 UTF-8 无 BOM 的 `latest.json`。

构建脚本 `installer/build_release.ps1` 也会检查内置公钥存在且符合 64 位小写十六进制，否则终止构建。

## 验签失败的行为

- `check_update`：解析清单后先验签。失败时返回错误信息，`available = false`，不显示可安装更新。
- `install_update`：解析清单后第一件事就是验签。失败直接返回错误，不进入版本比较、路径规范化、SHA-256 校验或安装器启动。
- 没有 debug 开关、环境变量或 `cfg(test)` 可以绕过验签。
- 验签通过后仍保留 SHA-256 校验和路径检查，作为纵深防御。

## 密钥轮换

当前应用只内置一把公钥。轮换不能只替换 `update_signing_pub.hex`，否则旧版本会拒绝新清单。推荐流程：

1. 发布一个过渡版本，同时内置旧公钥和新公钥（需要改验签代码支持多把公钥）；
2. 用新私钥签名过渡版本之后的更新；
3. 确认用户已升级到支持双公钥的版本后，再移除旧公钥。

旧版本无法验证新密钥，因此轮换必须保留一段过渡期。

## 威胁模型

能防住：

- 本机更新目录被其他进程/低权限用户替换安装包或清单；
- 清单字段被篡改（版本、文件名、SHA-256、说明文字）；
- 攻击者只改安装包而不改签名清单。

防不住：

- 构建机或私钥被控制（攻击者可以用真私钥签名恶意更新）；
- 用户账户被完全控制，或本机管理员替换应用二进制/内存；
- 应用自身被替换成不验签的版本；
- 操作系统/WebView2 层被攻破。

正式对外分发仍建议购买代码签名证书并对安装包/可执行文件签名；Ed25519 清单签名解决的是「更新清单真实性」，不能替代代码签名和构建链安全。
