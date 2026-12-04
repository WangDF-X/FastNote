# SET-04 手动检查更新

> 文档编号：SET-04 ｜ 模块：08 设置中心 ｜ 状态：Confirmed ｜ 更新日期：2026-11-21
> 上游：[SET-03](03-hotkeys-task-prefs-and-about.md)、[ARCH-01](../00-architecture/01-tech-and-runtime.md)、[ARCH-06](../00-architecture/06-platform-integration.md) ｜ 下游：[SET-05](05-update-dependency-review.md)、更新检查实现、发布流水线、[QA-03](../10-quality/03-test-strategy.md)

---

## 1. 目的与当前状态

定义 v1 Windows x64 关于页「检查更新」的唯一网络边界，包括更新源、触发时机、版本通道、结果呈现、下载、真实性校验和隐私约束。

> **2026-11-21 第一轮确认：** 更新源采用公开仓库 `WangDF-X/FastNote` 的 GitHub Releases；只在用户点击「检查更新」时联网；v1 只检查稳定版。
>
> **2026-11-21 第二轮确认：** 发现新版本后由应用直接下载 Windows 安装包；信任链采用 HTTPS + SHA-256 + Ed25519 签名清单；校验成功后仍需用户确认「安装并重启」，不做静默安装。
>
> **2026-11-21 第三轮确认：** Windows v1 使用系统 WinHTTP；按钮旁常驻显示联网与隐私说明；采用固定 HTTPS 主机、最多 5 次受控重定向、严格响应/下载上限与超时，失败不自动重试。
>
> **2026-11-21 第四轮确认：** 稳定版标签使用严格 `vMAJOR.MINOR.PATCH`；每个 Release 固定三个更新资产；签名清单内置不超过 8 KiB 的纯文本中文摘要，应用另提供固定 GitHub Release 页面查看全文。
>
> **2026-11-21 第五轮确认：** Ed25519 私钥采用离线加密、人工签名，不进入 GitHub 或 CI；安装交接复用当前 FastNote 可执行文件的临时副本作为一次性 helper，helper 离线复验后启动可见 MSI，完成后重开 FastNote。
>
> **2026-11-21 第六轮确认（Q-SET-17）：** 运行时采用精确锁定的 `ed25519-dalek 3.0.0`、`sha2 0.11.1` 与既有 `base64 0.23.1`；离线私钥使用经 Sigsum 验证、精确锁定的官方 `age 1.3.2` CLI，以 passphrase 模式的 age v1/scrypt 容器保存；Windows 安装身份固定为纯 per-user MSI，helper 使用受限继承的进程句柄和句柄绑定文件完成离线交接。

本文件的产品、安全与技术问题已全部关闭，状态为 **Confirmed**。这只授权后续在独立 feature 分支按本文实现；当前仓库尚无正式 MSI 定义、发布流水线、生产密钥或稳定 GitHub Release，因此当前分支不得新增更新依赖、网络请求或安装代码。关于页更新区可以使用明确标注的本地演示数据验证排版与状态切换，但演示结果不代表真实检查通过。

---

## 2. 已确认：更新源与通道

| 项目 | v1 决策 |
| --- | --- |
| 权威发布源 | 公开 GitHub 仓库 `https://github.com/WangDF-X/FastNote` 的 Releases |
| 元数据查询 | GitHub REST API 的公开稳定版端点：`GET https://api.github.com/repos/WangDF-X/FastNote/releases/latest` |
| 身份验证 | 匿名 HTTPS；应用不携带 GitHub token，不要求用户登录 GitHub |
| 发布通道 | 仅稳定版；草稿和 `prerelease=true` 的预发布版本不参与 v1 比较 |
| 平台 | 只处理 Windows x64 发布信息；未来平台不得复用错误的安装资产 |

- 普通 Git tag 不等同于可用更新；只有已发布的 GitHub Release 才能进入检查结果。
- 仓库当前尚未发布稳定 Release。首个稳定版、资产命名、版本标签格式和发布门禁必须在启用入口前固化。
- v1 不提供测试版/Beta 通道设置，也不读取分支、commit 列表、Actions 构建产物或第三方下载站。
- 更新源地址编译进应用，不从远程响应、数据库或命令行接受替代 API 主机；更换仓库或源需要发布新版本并修改本规格。

---

## 3. 已确认：联网时机

只有用户在关于页主动点击「检查更新」才允许创建一次更新查询。以下行为均不得触发请求：

- 应用启动、开机自启或 `--hidden` 冷驻留。
- 打开/聚焦主窗口、进入关于页、显示悬浮球或托盘。
- 定时器、跨日、空闲检测、系统恢复联网或失败后的后台重试。
- 备份、导入导出、提醒调度以及任何业务数据读写。

因此 v1 不新增「自动检查更新」开关、上次检查时间设置键或后台调度器。完全不使用该按钮时，FastNote 运行时不会因更新功能联网。

---

## 4. 已确认：下载与安装交互

发现比当前版本更新的稳定版后，关于页显示目标版本和明确的「下载更新」操作。用户点击后由 FastNote 下载 Windows x64 安装包，并显示字节进度与取消操作；检查本身不得未经第二次操作自动开始下载。

下载和全部真实性校验成功后显示确认对话框，主操作为「安装并重启」，默认焦点为「取消」。只有用户再次确认后，FastNote 才保存当前草稿、停止后台服务、退出当前进程并启动可见的 per-user 安装流程；不得使用静默参数、隐藏安装窗口或绕过安装器提示。安装成功后按 §10 的已确认交接契约启动新版本。

- 下载取消、网络失败、校验失败或确认框取消都不得修改当前安装和用户数据库。
- 未完成或校验失败的安装包不得执行；临时文件及已验证包按 §10.4 的已确认期限清理。
- 升级仍须遵循 ARCH-06：普通用户权限、覆盖安装、保留 `%LOCALAPPDATA%\FastNote\`，启动后再按既有迁移流程处理数据库。
- v1 不做后台预下载、静默安装、强制更新或自动降级。

---

## 5. 已确认：安装包信任链

v1 使用三层保护，三者缺一不可：

1. **HTTPS：** 元数据、签名清单、签名和安装包都只通过 HTTPS 获取。
2. **Ed25519 签名清单：** FastNote 二进制内置受信任 Ed25519 公钥；发布方用不随应用分发的私钥，按 §8.4 对固定域分隔符与清单原始 UTF-8 字节生成 detached signature。应用先限制清单/签名大小并验证签名，验证成功前不得信任其中的版本、文件名、大小或哈希；协议不接受远程任意 URL。
3. **SHA-256 安装包校验：** 已签名清单包含 Windows x64 安装包的精确字节数和 SHA-256。应用流式下载到受控临时文件并同步计算哈希；实际大小与 SHA-256 都完全匹配后，安装包才进入“可安装”状态。

Ed25519 私钥不得写入源码、仓库、应用、Release 资产、日志或普通构建产物；应用只包含公钥。清单 schema、公钥 ID、私钥保存、轮换和泄露恢复流程以 §8–§9 及 §11.2 为准。

本方案不把 GitHub HTTPS 或单独 SHA-256 当作发布者证明：GitHub Release 中的安装包、哈希和清单即使被同时替换，没有离线私钥也无法产生有效 Ed25519 签名。

> **已接受的 Windows 体验取舍：** v1 不把商业 CA 的 Authenticode 证书作为更新门槛。FastNote 能用内置公钥验证包来自项目发布密钥，但 Windows 安装界面/SmartScreen 仍可能显示“未知发布者”或警告；应用不得伪称安装包已获 Windows 可信发布者认证，也不得试图隐藏该提示。未来增加 Authenticode 可作为额外一层，不取代 Ed25519 + SHA-256。

---

## 6. 已确认：WinHTTP 与严格网络边界

Windows v1 复用已有 `windows` crate 的 `Win32_Networking_WinHttp` feature，使用系统 WinHTTP + Schannel，同步调用放在单个可取消短任务线程；不得阻塞 UI 或 DB worker，也不引入 Tokio、独立 TLS/根证书库、浏览器/WebView、PowerShell、`curl.exe` 或 shell 命令。

### 6.1 请求与 TLS

- 只允许 HTTPS 443；系统证书链和主机名验证必须成功，禁止设置任何忽略证书错误、未知 CA、过期证书、错误用途或弱签名的安全 flag。
- 使用系统 WinHTTP 自动代理发现；不弹代理凭据对话框、不读取浏览器 cookie、不发送服务器默认凭据、不在应用中保存代理账号/密码。需认证代理导致失败时明确提示用户检查系统代理。
- 所有请求使用 `GET`，不发送 request body、cookie、Authorization、设备标识、遥测或业务数据。固定请求头仅为 `Accept`、GitHub API 版本及 `User-Agent: FastNote/<app-version>`；版本号是必要兼容信息，不包含 build hash、OS 用户名或设备信息。
- 禁用 HTTP 内容自动解压，所有上限按实际网络响应字节计；响应 `Content-Length` 已超限时在读取 body 前拒绝，缺失或伪造长度时仍以流式实际计数兜底。

### 6.2 主机与重定向白名单

应用手动处理每一跳，最多 5 次；每跳都重新解析并要求 HTTPS、无 user-info、默认 443 端口且主机精确命中下表。禁止 HTTPS→HTTP、IP 字面量、非默认端口、后缀/同形域名及白名单外主机。

| 用途 | 允许主机/路径 |
| --- | --- |
| 最新稳定 Release 与 asset API | `api.github.com/repos/WangDF-X/FastNote/releases/...` |
| Release 页面/固定下载入口 | `github.com/WangDF-X/FastNote/releases/...` |
| GitHub Release 资产跳转 | `release-assets.githubusercontent.com`、`objects.githubusercontent.com`、`github-releases.githubusercontent.com` |

资产 CDN 上的签名查询参数允许透传但不得写日志；它们只可由受信任 GitHub API/下载入口的重定向得到，签名清单中的任意 CDN URL不能绕过起始地址与资产 ID/名称契约。GitHub 未来若改变正式资产域名，旧客户端安全失败并提示浏览器访问发布页；不得用 `*.githubusercontent.com` 通配符静默扩权。

### 6.3 大小、超时、重试与取消

| 项目 | v1 上限 |
| --- | ---: |
| Release JSON 元数据 | 1 MiB |
| Ed25519 签名清单 | 64 KiB |
| Detached signature | 1 KiB |
| Windows x64 MSI | 100 MiB |
| DNS/连接超时 | 每阶段 10 秒 |
| 发送/响应头/相邻读取空闲超时 | 每阶段 30 秒 |
| HTTP 重定向 | 最多 5 次 |
| 应用级自动重试 | 0 次 |

总下载不设置一个可能误伤慢速网络的固定墙钟时限，但每次读取必须受 30 秒空闲超时和用户取消控制；每读一个 64 KiB 块检查取消、实际字节数与 100 MiB 上限。失败后只由用户再次点击重试，不在后台或界面离开后自动重试。

### 6.4 隐私说明与日志

关于页按钮旁常驻显示：`仅在你点击时连接 GitHub；不发送任务、笔记、日记或设备标识。GitHub 会获得你的 IP 地址和 FastNote 版本。` 这是按钮行为说明，不新增首次确认弹窗或持久化同意键。

日志只允许记录本地生成的 `request_id`、操作阶段、目标主机类别（不含完整 URL/查询参数）、HTTP 状态类别、内部错误码、耗时和字节数；禁止记录 IP、DNS 结果、代理地址/凭据、响应正文、发布说明、重定向 URL、签名 URL、文件路径或用户数据。

---

## 7. 当前隐私边界

更新查询不得发送账号、设备 ID、安装 ID、数据库/schema 版本、设置、任务/小记/日记内容、文件名、路径、统计或遥测。GitHub/CDN 作为 HTTPS 服务提供方仍会看到连接源 IP、请求时间、FastNote 版本、请求的 Release/资产以及普通网络协议元数据；企业代理可能按其策略看到目标主机。FastNote 不建立账号、不设置 cookie、不使用 token，也不把检查结果回传给项目方。

日志不得记录完整响应正文、用户网络地址、代理凭据、下载 URL 查询参数或 GitHub 返回的用户信息；只记录 §6.4 的匿名技术结果。

---

## 8. 已确认：版本、资产与清单契约

### 8.1 版本判断

- workspace `package.version`、签名清单的 `version` 与 MSI `ProductVersion` 固定为 `MAJOR.MINOR.PATCH`；GitHub Release tag 必须精确为 `vMAJOR.MINOR.PATCH`。
- 三段均为十进制无符号整数，除单个 `0` 外不得有前导零；为与 Windows Installer `ProductVersion` 无损一一对应，范围固定为 `major, minor ∈ 0..=255`、`patch ∈ 0..=65535`。v1 拒绝缺段、额外段、空白、`+build`、`-prerelease`、超出上述范围或任何无法规范化的标签；项目版本即使尚未发布也不得越界。
- 按 `(major, minor, patch)` 字典序比较。远端更高才显示可下载更新；相等显示“当前已是最新稳定版”；远端更低显示“当前版本高于最新稳定版”，不提供降级。
- Release 必须为已发布、`draft=false`、`prerelease=false`，其 tag、清单版本、MSI 文件名和当前 Release 资产必须完全一致；不按发布时间决定新旧。

### 8.2 固定三个资产

版本 `X.Y.Z` 的稳定 Release assets 必须恰为下列三项，各有且仅有一个已上传资产；名称区分大小写，缺失、重复、任意额外资产或 `state != uploaded` 均拒绝更新：

```text
FastNote-X.Y.Z-windows-x86_64.msi
fastnote-update-v1.json
fastnote-update-v1.json.sig
```

GitHub 自动生成的 Source code archives 不属于 Release assets，不参与计数。应用按 Release JSON 中精确名称取得 asset ID，再从固定 API 路径下载；不得按 `.msi` 扩展名猜测或采用清单提供的任意 URL。

### 8.3 `fastnote-update-v1.json`

清单是 UTF-8、无 BOM、≤64 KiB 的严格 JSON；detached signature 覆盖下载到的**原始清单字节**，应用必须先验证签名再解析字段。`manifest_version=1` 的最小 schema：

```json
{
  "manifest_version": 1,
  "product": "FastNote",
  "channel": "stable",
  "version": "0.2.0",
  "tag": "v0.2.0",
  "published_at": "2026-11-21T10:00:00Z",
  "notes_zh_cn": "本版本修复若干问题并改进数据安全。",
  "windows_x86_64": {
    "file": "FastNote-0.2.0-windows-x86_64.msi",
    "size": 12345678,
    "sha256": "64位小写十六进制"
  }
}
```

- 必需字段不得缺失/重复，类型必须精确；未知字段、未知 `manifest_version`、非 `FastNote`、非 `stable`、非规范版本/时间、错误文件名、`size` 不在 `1..=100 MiB`、非 64 位小写 SHA-256 均拒绝。
- `notes_zh_cn` 是纯文本，不解析 Markdown/HTML/链接，UTF-8 大小 ≤8 KiB；允许换行，拒绝 NUL 和除换行/制表外的 C0 控制字符。UI 按纯文本显示并限制可视区域滚动，不执行内容。
- `published_at` 使用 RFC 3339 UTC `Z`，只供显示和审计，不参与版本新旧判断。
- Release 页面不由清单提供；应用由已验证 tag 构造固定 `https://github.com/WangDF-X/FastNote/releases/tag/<tag>`，用户主动点击「查看完整发布说明」才交给默认浏览器。

### 8.4 签名资产与结果状态

`fastnote-update-v1.json.sig` 是 UTF-8、无 BOM、≤1 KiB 的严格 JSON，字段固定如下：

```json
{
  "envelope_version": 1,
  "key_id": "primary-2026-01",
  "algorithm": "Ed25519",
  "manifest_sha256": "64位小写十六进制",
  "signature": "RFC 4648 标准 Base64（含 padding）"
}
```

- 必需字段不得缺失/重复，拒绝未知字段；`envelope_version` 只接受整数 `1`，`algorithm` 必须精确为 `Ed25519`。
- `key_id` 只允许 `[a-z0-9-]{1,32}`，必须命中当前二进制内置的活动主公钥或恢复公钥；远程内容不能增加公钥。
- `manifest_sha256` 必须等于原始 manifest 字节的 SHA-256；`signature` 解码后必须恰为 64 B，Base64 必须是唯一规范编码，不接受空白、URL-safe 字母表或无 padding 变体。
- Ed25519 的签名消息精确定义为 ASCII 域分隔符 `FastNote Update Manifest v1\n` 后直接拼接原始 manifest 字节；发布私钥不得用于其它协议或消息类型。应用使用严格 Ed25519 验证，不启用 legacy/malleability 兼容模式。
- 先按 64 KiB/1 KiB 上限读取原始 manifest/envelope，再严格解析 envelope、计算 manifest SHA-256、选择本地公钥并验签；只有全部成功后才解析和使用 manifest JSON。

启用实现时至少区分：检查中、已是最新、当前版本较新、发现更新、下载中、校验中、等待安装、已取消、无稳定 Release、网络失败、响应超限、发布契约错误、签名无效、大小/哈希不符。任何失败都不得降级为“已是最新”。

---

## 9. 已确认：离线签名与发布操作

### 9.1 私钥保管

- 首版在隔离环境生成两套互不相关的 Ed25519 密钥：日常发布的 `primary-YYYY-NN` 与紧急恢复的 `recovery-YYYY-NN`。FastNote 内置两个公钥及其固定角色，私钥绝不由应用生成或读取。
- 活动主私钥只存在于受控离线签名设备和两份**物理分离**的加密离线备份中；恢复私钥只保存在另一组物理分离的加密离线介质中，日常签名设备不持有其可解密副本。
- 主密钥与恢复密钥不得位于同一容器、介质或地点，不共用口令；不得在同一台设备或同一时段解密。任一地点失窃/损毁不能同时取得或销毁两套私钥。
- 私钥、seed、助记信息和解密口令不得进入 Git 仓库、GitHub Secrets、Actions/其它 CI、云盘、密码管理器共享项、Release、Issue、日志、诊断包或应用安装包。FastNote 源码与二进制只包含公钥。
- 私钥文件必须使用 §9.4 评审通过的带认证加密格式和强口令；备份介质、恢复演练和销毁继续遵循本节。正式生产密钥只能在发布工具实现、测试和离线环境门禁通过后生成。
- 至少每次正式发布前验证主密钥备份仍可读取其容器元数据；每年至少一次在隔离环境分别完成主/恢复备份的“从一份备份恢复 → 对带明确 TEST 标记且无法成为合法 Release 的假清单签名 → 用对应公钥验证”演练，不接触真实 Release。

### 9.2 人工签名发布顺序

```text
1. CI/受控构建环境产出 Windows x64 MSI，但不持有签名私钥
2. 发布者将候选 MSI 带入离线环境，并在那里重新计算精确大小与 SHA-256
3. 离线工具生成最终原始 manifest 字节并签名；随后锁定 MSI/manifest/signature 三者
4. 带回联网环境，用内置公钥复验签名、大小、SHA-256、版本及文件名
5. 先创建 Draft Release 并上传固定三资产；从 GitHub 重新下载后再次完整复验
6. 全部通过才发布为稳定 Release；失败删除/替换 Draft，绝不发布半套资产
```

上传后不得就地替换同版本资产。任何字节变化都必须重新离线签名；已经公开的稳定 Release 资产保持不可变。发布操作保留版本、三个 SHA-256、签名 key ID 和双人/单人复核结果，但不记录私钥信息。

### 9.3 轮换与泄露响应

- **正常发布：** 只接受当前主密钥签名。恢复密钥不参与日常 Release，也不因定期发布而解密。
- **恢复密钥需更换、主密钥仍可信：** 当前主密钥签一个过渡稳定版；新二进制移除旧恢复公钥并内置新恢复公钥，主密钥不变。旧客户端即使跳过过渡版，未来主密钥签名仍可验证。
- **主密钥丢失或疑似泄露：** 立即撤下可疑 Release、冻结普通发布并轮换 GitHub/CI 凭据；恢复密钥只用于签下一个更高 SemVer 的安全恢复版。该版本把原恢复密钥**晋升为新的主密钥**、移除旧主公钥，并内置在独立环境新生成的恢复公钥。后续 Release 继续由晋升后的密钥签名，因此未安装中间版本的旧客户端仍能直接验证。
- 使用本地恢复公钥验证到的更新必须在 UI 明确标记「安全恢复更新」，但仍由用户确认下载和安装；不得强制静默升级。
- **两套私钥同时丢失/疑似泄露：** 旧客户端不存在可信的应用内恢复路径。立即停止/撤下应用内更新资产并发布站外安全公告；用户必须通过独立可信渠道手工安装带新信任根的版本，不能用远程未受信密钥列表自救。
- 已知泄露密钥签出的客户端在安装恢复版前仍存在被攻击窗口，这是公钥预置模型无法消除的限制；发布说明和安全公告不得声称远程撤销能立即保护尚未更新的旧客户端。

密钥 ID 永不复用。新版本可以移除旧公钥，但不得从网络动态替换当前信任根；公钥集合变化必须通过当前客户端已信任的主/恢复密钥签名版本交付。

### 9.4 已确认：私钥容器与离线签名工具

- 主/恢复私钥各自保存为独立的 **age v1 二进制容器**，使用官方 `age 1.3.2` CLI 的交互式 `--passphrase` 模式；禁止 armor、插件、SSH identity、环境变量/命令行口令或自定义加密格式。容器使用 age v1 的 scrypt recipient（16 B 随机 salt，`N=2^18, r=8, p=1`，主内存成本约 256 MiB）及 ChaCha20-Poly1305 认证加密；解密只接受单一 scrypt stanza、精确 `logN=18` 和规范容器，拒绝被调低/调高的 KDF 参数。官方 CLI 的解密默认并非只接受 `18`，签名工具必须在启动 age 前有界检查容器头与 KDF，并保持输入文件身份和字节不变；不得假设仅锁定工具版本就能约束解密工作因子。
- 每把密钥使用独立、随机生成且不复用的高熵口令；口令与对应容器不存放在同一介质/地点，也不得写入脚本、shell history、环境变量、剪贴板、日志或云端。口令最少 10 个由可信本地词表随机生成的词或等强度（至少 128 bit 熵），不使用人脑自选短语。
- 正式使用前，在已可信环境取得官方 `age-v1.3.2-windows-amd64.zip`，固定校验其 SHA-256 `f48d8f8f9ebe903ab5027ed067652f2cc1db94bc206976430133b905dcd8e8c7`，并按 age 项目 `SIGSUM.md` 使用固定 age 发布公钥、`sigsum-verify 0.13.1` 与 `sigsum-generic-2025-1` 验证配套 proof；两项都成功才把解压后的 `age.exe` 写入只读工具清单并转移到离线介质。仅校验 GitHub 同源哈希、仅 HTTPS 下载或 PATH 中同名程序均不够。工具升级必须独立复审和重新锁定，不得在发布时自动更新。
- `fastnote-release-sign` 是独立、仅离线构建的 Rust CLI，不加入 FastNote workspace 和安装包；它精确锁定与运行时相同的 `ed25519-dalek 3.0.0`、`sha2 0.11.1`，但签名工具单独为 dalek 启用 `zeroize`，并直接精确锁定 `zeroize 1.9.2`（关闭默认 features），生成规范 manifest/envelope、计算 MSI 哈希并签名。工具每次启动校验自身版本、固定 age 可执行文件哈希及输入路径，不联网、不读 Git 配置、不调用 shell。
- 明文 seed 只允许通过匿名管道从 `age.exe --decrypt <容器>` 流入签名进程；不落盘、不进入命令行/环境变量/剪贴板/日志。签名工具只接受固定 32 B seed，并须等到管道 EOF 和 age 进程成功退出后才签名；管道读取缓冲、seed 与任何额外私钥副本都置于 `Zeroizing`/drop 清零容器，`SigningKey` 依赖 dalek 的 `zeroize` drop，避免普通复制。派生公钥必须与命令行指定且内置于审核配置的 `key_id` 完全匹配；正常及 `Result` 错误退出均须经过自动清零，不以手写尾部清零作为唯一保障。持钥阶段禁止主动 `panic`、`process::exit` 或 `abort`；`panic=abort`、外部强制终止或系统崩溃不能保证运行 drop，清零也不承诺消除 OS 交换/转储中的副本，离线环境须禁用签名工具崩溃转储并防护交换/休眠数据。发布者须在隔离环境目视确认版本、key ID、MSI 文件名/大小/SHA-256 和摘要，再进行一次独立验签。
- 新建/轮换容器时在一次隔离会话内生成 seed、用 `age --passphrase` 交互加密到 create-new 临时文件、完整解密和公钥复验后才原子改名；明文临时文件禁止出现。主/恢复容器及其口令的备份、恢复演练和物理隔离继续遵循 §9.1。

---

## 10. 已确认：一次性更新 helper

### 10.1 形态与隔离

- 不新增常驻 `updater.exe`、服务、计划任务或自启动项。用户确认「安装并重启」后，当前 FastNote 把**自身当前已安装可执行文件**复制到 `%LOCALAPPDATA%\FastNote\updates\staging\<随机会话ID>\fastnote-update-helper.exe`，以专用 `--update-helper-v1` 模式启动。
- staging 根目录新建时拒绝覆盖，仅可复用通过 §10.2 相同路径/ACL/身份检查的已有安全根；本次随机会话目录始终 create-new 并使用当前用户专属权限。会话 ID 使用系统安全随机源。helper 只接受固定 staging 根下的本次会话描述，不接受网络 URL、任意命令、任意安装程序路径或相对路径。
- helper 模式不创建 Slint 主界面/托盘/悬浮球，不打开业务数据库、不申请正常单实例锁、不联网，也不读取正文；只执行等待、离线复验、启动系统安装器、等待结果、重开应用和清理。仅在无法安全重开应用时允许 §10.3 规定的最小原生错误提示，不因此初始化普通应用服务。
- helper 不因远程清单指示复制/启动别的可执行文件；其可执行 bytes 来自当前安装，创建后在启动前与源文件逐字节哈希一致。helper 启动后 Windows 文件锁防止其运行中被替换。

### 10.2 安装身份与 helper API

- v1 发布包是**纯 per-user、Windows Installer 5.0、x64 MSI**：`ALLUSERS` 为空，不提供 per-machine/双用途选择，不请求提升；安装根固定为当前用户的 `FOLDERID_UserProgramFiles\FastNote`。同一产品线 `UpgradeCode` 固定，每个稳定版 full-MSI major upgrade 使用新的 `ProductCode`/`PackageCode`；安装器设置 `ARPINSTALLLOCATION`，拒绝降级并保留 `%LOCALAPPDATA%\FastNote` 数据。
- 应用编译进固定 `UpgradeCode`；启动时使用 Windows Installer 的相关产品枚举取得 ProductCode，再以 `MsiGetProductInfoExW` 明确校验当前用户安装上下文，只接受唯一、`INSTALLSTATE_DEFAULT`、per-user unmanaged 的已安装产品。`AssignmentType=0` 只能作为附加断言，不能单独区分 advertised、per-user managed 与 unmanaged。`InstallLocation`、当前 exe 经句柄取得的最终规范路径和固定安装根必须一致，exe 文件名必须为 `fastnote.exe`，MSI `VersionString` 必须等于当前严格三段应用版本；零个、多个、advertised、managed、per-machine、路径/reparse/版本异常都视为不可直接更新，只提供固定 Release 页面。
- helper 的启动入口固定为 `fastnote-update-helper.exe --update-helper-v1 --session <32位小写十六进制> --parent-handle <当前进程内规范无符号十进制句柄值>`；不得接受父 PID、任意根目录、URL、安装器路径、重启路径或附加 MSI 参数。Windows 继承句柄在子进程中保持相同值与访问权，handle list 本身不会告诉 helper 该值，因此必须显式传递；该值仅指向已由 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 限定继承的最小权限句柄，不作为身份信任根。会话 ID 由 `BCryptGenRandom(BCRYPT_USE_SYSTEM_PREFERRED_RNG)` 生成，helper 只从已验证的固定 staging 根和精确文件名推导 `handoff-v1.json`、manifest、signature 与 MSI。
- 主程序为 helper 创建一个只含 `SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION` 的真实父进程句柄，并用 `STARTUPINFOEX` + `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` **只继承该句柄**；其它句柄不继承。会话描述记录父进程 creation time、源 exe SHA-256、目标版本、固定资产名/大小/哈希、manifest/envelope 原始字节的 SHA-256 和当前安装 ProductCode；不含 URL、任意命令或用户数据。helper 校验继承句柄指向的 PID、creation time 与映像最终路径后等待句柄 signaled，不按 PID 轮询。
- 新建会话目录、helper、描述和三个资产都使用 create-new/拒绝覆盖；staging 根按 §10.1 新建或验证后复用。创建和每次重开时逐级以句柄检查最终路径、所有者/ACL、文件 ID、link count 与 reparse 属性，任何祖先/对象是 reparse point、文件存在额外 hard link、超出固定根或发生身份变化即失败。验证后的 helper/MSI/manifest/envelope 句柄在使用期间保持打开并拒绝删除/写共享；启动 `msiexec` 前再次比较 MSI 文件 ID、link count、大小与 SHA-256，避免“先检查路径、后按路径执行”的替换窗口。
- helper 与主程序共用同一纯 Rust `UpdateTrust` 内部适配器和固定测试向量；只有普通应用模式会调用网络获取/进度 API，helper 模式必须在任何网络初始化前分流且不得调用 WinHTTP。helper 是当前 FastNote 二进制副本，因此仍包含同一平台代码，不能声称产物未链接 WinHTTP。`fastnote-app` 负责状态机、严格 JSON/版本/资产契约、哈希与 Ed25519 验签；`fastnote-platform` 只封装 WinHTTP、系统随机、文件/进程句柄、MSI inventory 和 `CreateProcessW`，不解析远程业务字段。

### 10.3 安装交接

1. 主程序再次确认 manifest Ed25519 签名、MSI 大小/SHA-256、目标版本和 staging 路径。
2. 主程序冲刷当前草稿、停止接受新写命令并完成正常 checkpoint；任一保存失败则取消交接，保持应用和输入可用。
3. 主程序按 §10.2 的受限 handle list 启动 helper；命令行只含固定模式、随机会话 ID 和该受限继承句柄在子进程中的数值，父进程身份及会话内容由句柄所指内核对象和固定描述共同验证，不得只凭数值或可复用 PID 判断退出。
4. helper 独立重复验证签名、manifest 契约、MSI 大小和 SHA-256，然后等待原 FastNote 完全退出；超时或复验失败时绝不启动 MSI。
5. helper 通过 `GetSystemDirectoryW` 定位并以 `CreateProcessW` 启动 `msiexec.exe /i <绝对MSI路径>`，执行**可见、非静默**的 per-user MSI 并等待退出码；`lpApplicationName` 使用系统目录绝对路径，不经 shell/PATH，不附加 `ALLUSERS`、`MSIINSTALLPERUSER` 或远程参数。发布门禁要求正常升级无需重启 Windows；运行时 `0` 视为成功、`1602` 视为用户取消，其它值（含意外 `3010`）均按明确结果处理，不循环重试或自动重启系统。
6. 安装器返回成功后重新校验唯一 MSI 安装身份及其版本等于已验证目标版本，再从该身份对应的稳定绝对路径启动 FastNote；取消或失败时优先重新打开仍可用的 FastNote，并传递不含敏感数据的本地结果码，由应用显示中文结果。若安装失败且应用路径已不可用，helper 只显示最小原生错误和固定 Release 页面入口，不执行其它下载或修复命令。

直接更新只对通过正式 per-user MSI 安装且安装身份可验证的 FastNote 开放；便携版、开发构建、安装身份缺失或 staging 不可安全创建时不下载/执行 MSI，只允许用户打开固定 Release 页面手工处理。

### 10.4 临时文件与并发

- 下载/校验期间可取消；安装交接开始后不再接受第二个更新任务。存在正在提交的数据管理任务、未能保存的草稿或应用退出保护时，「安装并重启」保持禁用并说明原因。
- 校验失败的文件立即关闭后删除；用户取消安装或安装失败后清理本次 MSI/manifest/signature。helper 无法删除自身时，由重开的 FastNote 只在固定 staging 根内清理本次会话；启动时也可删除超过 7 天且不属于活动会话的旧目录，拒绝 symlink/reparse point。
- 更新下载不占用 DATA 全局任务槽位，但安装交接必须与数据任务的 `committing` 阶段互斥；两者都不得造成数据库部分写入。

---

## 11. 技术依赖评审与实现门禁

### 11.1 运行时依赖结论

正式实现时精确锁定并直接声明：

```toml
ed25519-dalek = { version = "=3.0.0", default-features = false }
sha2 = { version = "=0.11.1", default-features = false }
base64 = { version = "=0.23.1", default-features = false, features = ["std"] }
```

- 依赖放在 `fastnote-app`：更新协议、严格解析、SHA-256 和 `VerifyingKey::verify_strict()` 属于应用编排/信任策略；`fastnote-core`、`fastnote-ui`、`fastnote-store` 不依赖密码库。`fastnote-platform` 只为 Windows API 增加 `Win32_Networking_WinHttp`、`Win32_Security_Cryptography`、`Win32_Storage_FileSystem`、`Win32_System_ApplicationInstallationAndServicing` 等最小 feature，不持有第三方加密类型。
- 运行时 `ed25519-dalek` 必须关闭默认 features；不启用 `batch`、`digest`、`fast`、`hazmat`、`legacy_compatibility`、`pem`、`pkcs8`、`rand_core`、`serde` 或 `zeroize`。运行时只验签、不生成/加载私钥；每次使用 `verify_strict()`，禁止退回普通 `verify()` 或批量验证。离线签名工具是独立依赖图，必须按 §9.4 启用 dalek `zeroize` 并直接锁定 `zeroize 1.9.2`。`sha2` 关闭默认 `alloc/oid`；Base64 必须使用标准字母表、要求规范 padding 且拒绝非零尾随位。虽然 FastNote 的直接声明关闭 `base64` 默认 features，但当前 Slint/usvg 依赖仍通过 Cargo feature 合并启用 `simd-unsafe`；实现不得声称最终二进制已禁用该 feature，须使用普通 `general_purpose::STANDARD` engine，不调用 SIMD 专用/unchecked API，并在 Slint 依赖变化时复审合并后的 feature 图。
- `ed25519-dalek 3.0.0`/`curve25519-dalek 5.0.0` 为 BSD-3-Clause、MSRV 1.85；`sha2 0.11.1` 为 MIT OR Apache-2.0、MSRV 1.88；其余新增依赖许可证均在当前 `deny.toml` 允许范围，低于项目 MSRV 1.92。未引入网络栈、async runtime、遥测或系统密码库。
- 2026-11-21 Windows x64、Rust 1.99.1、`opt-level=3`、thin LTO、`panic=abort`、strip 的抗优化最小程序量测：空程序 119,296 B；`SHA-256 + Base64` 148,480 B（+29,184 B）；`ed25519-compact 2.6.1` 方案 173,056 B（+53,760 B）；采用方案 212,992 B（+93,696 B）。采用方案较 compact 多 39,936 B，但有明确 MSRV、成熟维护群体及专用严格验证 API；该比较不承诺最终 FastNote EXE 增量。
- 候选图已通过当前许可证检查和当日在线 RustSec advisory 检查；未发现命中公告。正式接入及每次发布仍须用最终 `Cargo.lock` 重新运行最新 `cargo deny check licenses` 与 `cargo deny check advisories`，高危/严重密码学公告不得通过新增 ignore 放行。

### 11.2 恶意样例与发布门禁

实现 PR 必须以固定合法向量和变异语料自动覆盖：

1. manifest/envelope 的 BOM、非 UTF-8、重复/未知/缺失字段、错误类型、超限、控制字符、非规范时间/SemVer/哈希/Base64、Windows Installer 版本范围越界、错误 key ID/algorithm/domain separator；签名正确但 Release tag、资产名/ID/大小或 MSI 哈希不一致仍拒绝。
2. Ed25519 错消息/公钥/签名、截断/加长签名、非规范 `S`、小阶或非规范公钥/`R`、legacy malleability 向量；只能 `verify_strict()` 成功后解析 manifest。
3. HTTP 的 404/403/429/5xx、缺失/伪造 `Content-Length`、chunked 超限、停滞、取消、重定向环/第 6 跳、HTTP 降级、IP/端口/user-info、同形/后缀域、非白名单 CDN、压缩响应、代理认证与 TLS 失败；不得自动重试、落完整 URL/正文或把失败显示为最新。
4. 下载中的截断/追加/替换、声明/实际大小边界、哈希不符、同名资产重复、任意额外 Release asset、旧/相等/超前版本、恢复密钥 UI 标记；校验失败的 MSI 永不进入 `CreateProcessW`。
5. helper 的伪造会话 ID/描述、额外参数、伪 PID、PID 重用、错误 inherited handle/creation time/image、父进程未退出、会话重放、staging/文件 reparse 与硬链接/替换、ACL/所有者异常、文件 ID 变化、并发双 helper及超时；启动前任一异常不得调用 MSI 或任意路径程序。另覆盖已确认的一次 MSI 调用退出 `0/1602/3010/其它` 的版本复验和恢复，不因安装器取消/失败进行第二次调用。
6. MSI 门禁覆盖标准用户首次安装、`0.1.0→0.2.0→0.3.0` 连续及跳版 full-MSI major upgrade、相同/更低版本拒绝、ProductCode 每版变化而 UpgradeCode 固定、per-user context 和 `ARPINSTALLLOCATION`、安装路径/数据/自启/通知身份保留、取消/失败回开旧版、卸载保留数据；per-machine、便携和开发构建只允许浏览器手工路径。
7. 离线工具覆盖错误/损坏容器、错误口令、非 scrypt/多 stanza、`logN != 18`、seed 长度、公钥与 key ID 不符、MSI/manifest 在签名前后变化、管道中断或 age 非零退出、临时输出碰撞、正常/`Result` 错误清零路径及独立复验；异常终止不得留下有效签名输出，但不冒称 drop 必定执行。测试用密钥明确标记 TEST，绝不与生产公钥/Release 混用。

启用关于页入口前还必须具备：正式 WiX MSI 定义和稳定安装身份、隔离环境生成的双公钥（私钥容器不入库）、可复现发布 playbook、至少一个只用于 staging 的私有/草稿端到端样例、公开稳定 Release 固定三资产，以及更新功能的 Windows x64 手工验收记录。缺一项时编译期/运行时门禁均保持入口禁用。

---

## 12. 验收标准

| 编号 | 验收标准 |
| --- | --- |
| AC-SET-38 | 用户不点击时无更新网络活动；点击检查、点击下载、确认安装是三个独立意图；检查/下载/校验及安装确认前的取消/失败不修改当前安装或数据库，确认后按 §10.3 的保存、退出、MSI 回滚/恢复契约处理。 |
| AC-SET-39 | 只接受严格稳定版本与固定三资产；原始 manifest 经内置主/恢复公钥 `verify_strict()` 成功后才解析，MSI 精确大小和 SHA-256 成功后才可安装。 |
| AC-SET-40 | WinHTTP 只访问 §6 白名单 HTTPS 主机/路径，遵守 5 跳、大小、超时、无重试和隐私日志边界；网络/契约/签名失败均明确区分且不伪装最新。 |
| AC-SET-41 | 正式 per-user MSI 安装身份唯一且与当前 exe 规范路径匹配；便携、开发、per-machine、身份/路径异常时禁用直接下载与安装，仅打开固定 Release 页面。 |
| AC-SET-42 | helper 只继承一个受限父进程句柄，离线重复全部验证并绑定 staging 文件身份；伪造/重放/reparse/替换/PID 重用均不能启动 MSI 或任意程序。 |
| AC-SET-43 | MSI 可见且不静默；成功重开新版本，取消/失败优先恢复旧版本并给出中文结果；升级/卸载不删除 `%LOCALAPPDATA%\FastNote` 用户数据。 |
| AC-SET-44 | 主/恢复私钥分别使用已验证并锁定的 age 1.3.2 scrypt 容器与高熵独立口令；明文 seed 不落盘，发布、轮换、年度恢复演练及双钥失守流程按 §9 留证。 |
| AC-SET-45 | §11.2 自动恶意样例、最终依赖许可证/漏洞审计、MSRV/Release 构建及 Windows x64 MSI 手工矩阵全部通过后才能启用更新入口。 |

---

## 13. 决策记录

| 编号 | 问题 | 当前处理 |
| --- | --- | --- |
| Q-SET-11 | 更新源、联网时机、发布通道 | **已关闭（2026-11-21）：** GitHub Releases；仅点击联网；仅稳定版 |
| Q-SET-12 | 发现新版本后的下载与安装交互 | **已关闭（2026-11-21）：** 应用直接下载；校验成功后由用户确认「安装并重启」；不静默安装 |
| Q-SET-13 | Release 元数据和 Windows 安装包如何验证发布者与完整性 | **核心方案已关闭（2026-11-21）：** HTTPS + SHA-256 + Ed25519 签名清单；密钥运维见 Q-SET-16 |
| Q-SET-14 | Windows HTTP 实现、固定主机/重定向、必要请求头、代理、TLS、超时、响应上限、重试、日志与隐私告知 | **已关闭（2026-11-21）：** WinHTTP；常驻说明；严格白名单与上限；无自动重试 |
| Q-SET-15 | 版本标签/比较规则、Release 资产契约、结果状态、发布说明与安装交接 | **已关闭（2026-11-21）：** 严格 SemVer、固定三资产、签名纯文本摘要 + 固定发布页、一次性临时 helper + 可见 MSI |
| Q-SET-16 | Ed25519 私钥保管、公钥 ID/轮换、密钥泄露后的恢复与发布门禁 | **已关闭（2026-11-21）：** 主密钥 + 独立恢复密钥；固定 JSON envelope；离线加密人工签名；恢复密钥晋升轮换；双钥失守转站外手工恢复 |
| Q-SET-17 | 运行时 Ed25519/SHA-256 依赖、离线签名工具加密格式/KDF、MSI 安装身份与 helper API 的技术评审 | **已关闭（2026-11-21）：** `ed25519-dalek 3.0.0` + `sha2 0.11.1` + 既有 `base64 0.23.1`；经 Sigsum 验证并锁定的官方 age 1.3.2/scrypt 容器；纯 per-user MSI；受限继承句柄和句柄绑定 staging 文件 |

Q-SET-11..17 已全部关闭，本文件转为 `Confirmed`。确认文档不代表功能已经实现；入口启用仍受 §11.2 的依赖、签名、MSI、Release 与测试门禁约束。
