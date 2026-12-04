# SET-05 更新依赖技术评审

> 文档编号：SET-05 ｜ 模块：08 设置中心 ｜ 状态：Confirmed ｜ 更新日期：2026-11-24
> 上游：[SET-04](04-update-check.md)、[ARCH-01](../00-architecture/01-tech-and-runtime.md) ｜ 下游：更新检查实现、离线签名工具、[QA-03](../10-quality/03-test-strategy.md)

---

## 1. 结论

Q-SET-17 已关闭。FastNote 运行时采用精确锁定且关闭默认 features 的 `ed25519-dalek 3.0.0`、`sha2 0.11.1` 与当前锁文件已有的 `base64 0.23.1`；仅 `fastnote-app` 直接依赖并负责严格协议解析、SHA-256 与 `VerifyingKey::verify_strict()`。`fastnote-platform` 只扩展现有 `windows 0.62.2` 的最小 WinHTTP、系统随机、文件/进程句柄和 MSI inventory features。

离线生产私钥不用自定义格式或应用运行时 crate：采用经 Sigsum 验证并精确锁定的官方 `age 1.3.2` CLI、age v1/scrypt passphrase 容器。完整 KDF、工具供应链、MSI 身份、helper API 和恶意样例门禁以 [SET-04 §9–§11](04-update-check.md) 为唯一规范。

初始评审分支不修改 `Cargo.toml`、`Cargo.lock` 或生产代码；正式依赖只在 SET-04 实现分支按最终锁文件接入和复审。

```toml
ed25519-dalek = { version = "=3.0.0", default-features = false }
sha2 = { version = "=0.11.1", default-features = false }
base64 = { version = "=0.23.1", default-features = false, features = ["std"] }
```

---

## 2. 运行时候选比较

| 候选 | 结论 | 评审摘要 |
| --- | --- | --- |
| `ed25519-dalek 3.0.0` | **采用** | BSD-3-Clause、MSRV 1.85、维护群体和生态成熟；提供专门的 `verify_strict()`，可拒绝弱公钥、小阶 `R` 与签名可塑性；最小配置不启用随机密钥生成、随机数依赖、PEM/PKCS#8、serde 或 batch。`SigningKey::from_bytes` 等签名 API 仍存在，运行时须在调用层禁止私钥操作，不把 feature 关闭误称为剔除所有签名 API。 |
| `ed25519-compact 2.6.1` | 不采用 | MIT、关闭默认 features 后零运行时依赖且体积更小，普通 `verify()` 也执行规范编码/弱公钥检查；但 crate 未声明 MSRV，维护面较窄，且小阶分量验收准则与明确的 dalek strict API 不同。量测配置保留 `std`/`opt_size`，不启用 `random`。对可执行 MSI 的信任边界不以约 40 KB 节省换取更窄的审查面。 |
| Windows CNG Ed25519 | 不采用 | 可避免 Rust 曲线依赖，但 Windows 10 1809+ 不同构建的 Ed25519 provider/API 行为需要额外平台兼容验证，严格验收准则也不如选定 Rust API 显式；SHA-256 仍需另一实现。 |
| 自写 Ed25519/SHA-256 | 禁止 | 密码算法实现和验证准则不应由本项目自行维护。 |

### 2.1 SHA-256 与 Base64

- `sha2 0.11.1`：MIT OR Apache-2.0，MSRV 1.88；关闭默认 `alloc`/`oid`，流式处理 MSI，不将最多 100 MiB 文件整体读入内存。
- `base64 0.23.1`：MIT OR Apache-2.0，MSRV 1.71；当前已由 Slint/usvg 间接存在。FastNote 仍须直接声明以稳定 API，其自身声明关闭默认 features、只启用 `std`。但 Cargo features 是全图并集，当前 usvg 的默认依赖已启用 `simd-unsafe`，所以这不能保证最终二进制关闭该 feature；更新代码固定使用普通 `general_purpose::STANDARD` engine、不得调用 SIMD 专用/unchecked API，并在 Slint 依赖变化时复审合并 feature 图。标准 engine 要求规范 padding、拒绝非零尾随位，符合 SET-04 envelope 规则。
- Ed25519 本身内部使用 SHA-512；`sha2` 同时由 dalek 间接依赖和 FastNote 直接用于 manifest/MSI SHA-256，不代表把 MSI 哈希当作发布者签名。

---

## 3. 体积与依赖量测

2026-11-21 在 Windows x64、Rust 1.99.1、`opt-level=3`、thin LTO、`codegen-units=1`、`panic=abort`、strip 的抗常量折叠最小程序中：

| 构建 | Release EXE | 相对空程序 |
| --- | ---: | ---: |
| 空程序 | 119,296 B | — |
| `sha2 0.11.1` + `base64 0.23.1` | 148,480 B | +29,184 B |
| 上述 + `ed25519-compact 2.6.1` | 173,056 B | +53,760 B |
| 上述 + `ed25519-dalek 3.0.0` | 212,992 B | +93,696 B |

采用方案较 compact 候选多 39,936 B。数字仅用于同配置候选比较，不是最终 FastNote EXE/MSI 增量承诺；正式实现仍需记录接入前后 Release EXE/MSI、冷驻留和取消后线程/句柄回收，不得放宽 ARCH-01 的 25 MB 与 80/130 MB 预算。

采用方案新增运行时依赖图包括 `curve25519-dalek 5.0.0`、`curve25519-dalek-derive 0.1.1`、`ed25519 3.0.0`、`signature 3.0.0`、`subtle 2.6.1`、`sha2 0.11.1`、`digest 0.11.3`、`block-buffer 0.12.1`、`crypto-common 0.2.2`、`hybrid-array 0.4.15`、`typenum 1.20.1`、`cpufeatures 0.3.1`、`cfg-if 1.0.5` 及 derive 所需 proc-macro crates；不含网络、遥测、async runtime、系统 OpenSSL 或 C/C++ 密码库。

---

## 4. 许可证、MSRV、安全 API 与审计

- 所有新增许可证均命中当前 `deny.toml` 的 MIT、Apache-2.0、BSD-3-Clause 允许项；与项目 `GPL-3.0-only` 分发兼容。正式分发仍须把实际许可证文本加入第三方许可清单。
- 候选新增依赖中最高已声明 MSRV 为 `sha2 0.11.1` 的 1.88，低于项目 1.92。`subtle 2.6.1` 和 derive crate 未声明 MSRV，但候选图已在当前 Rust 1.99.1 构建。日常开发使用现有 stable，不要求本机额外安装或降级到 1.92；最低版本兼容构建可由持续集成或独立环境执行，须在正式发布/启用验收前单独完成，未测不得标为通过（ARCH-01 §2.1）。
- `ed25519-dalek` 在非 test/batch 配置禁止自身 unsafe；其 `curve25519-dalek`/`sha2` 后端包含经上游封装的 SIMD/常量表 unsafe。FastNote 不新增本地 unsafe 密码代码；依赖升级须重跑测试向量与审计。
- 运行时实现只允许 `VerifyingKey::from_bytes` + `verify_strict()`；禁止 `verify()`、batch、legacy compatibility、hazmat、prehash、自定义 digest 或远程公钥。固定公钥必须由离线标准 seed 派生，在构建/测试时验证非弱键并与登记 key ID/规范字节对应。`from_bytes` 本身采用 ZIP-215 点解码，`verify_strict()` 也不等同于拒绝一切带小阶分量的点；测试向量按所锁定上游 strict 准则逐项冻结，不把所有标记为 edge case 的合法向量一律断言拒绝。
- 两个候选图均于 2026-11-21 通过当前 `deny.toml` 许可证检查和在线 RustSec advisory 检查，未发现命中公告；未匹配当前项目其它依赖的 ignore 项只产生预期 warning。此结果不替代正式接入/发布当天基于最终 `Cargo.lock` 的最新审计，高危/严重密码公告不得新增 ignore 放行。

---

## 5. 离线私钥工具评审

| 候选 | 结论 | 理由 |
| --- | --- | --- |
| 官方 `age 1.3.2` CLI + passphrase | **采用** | 标准、带认证、流式 age v1 格式；交互式口令不进入参数/环境；默认 scrypt `N=2^18,r=8,p=1` 约 256 MiB，适合极低频离线发布；官方 Release 提供 Sigsum proof。 |
| Rust `age 0.12.1` 内嵌签名工具 | 不采用 | 可做单一可执行文件，但仍为 beta 0.x，默认依赖图包含远超本需求的 HPKE/PQ/i18n 等组件；增加离线工具供应链和审计面。 |
| 自定义 Argon2id + AEAD 容器 | 不采用 | KDF 可调但需自行定义版本、nonce/salt、AAD、解析和迁移，长期维护自定义密钥格式收益不足。 |

锁定对象是官方 Go `age 1.3.2`，不是 crates.io 上同名 Rust crate。正式取得工具时必须同时验证官方 Windows x64 ZIP 固定 SHA-256 和 age 项目文档中的 Sigsum proof/发布公钥；只信同一 GitHub 页面给出的哈希不构成独立发布者证明。

离线 `fastnote-release-sign` 与运行时分开配置：为 `ed25519-dalek 3.0.0` 启用 `zeroize`，并直接精确锁定 `zeroize 1.9.2`、关闭其默认 features（MIT OR Apache-2.0、MSRV 1.85；不启用 serde/derive/alloc）。seed/读取缓冲使用 drop 清零容器，dalek `SigningKey` 也在 drop 时清零；正常及 `Result` 错误路径由 drop 覆盖，但 `panic=abort`、外部强制终止或系统崩溃不能保证清零，不得冒称可消除 OS 交换/转储副本。该仅离线工具的新增清零依赖不计入 §3 的运行时量测；正式工具实现须另以独立锁文件复审、构建和记录体积。容器、口令、匿名管道、清零路径与恢复演练详见 SET-04 §9.4。

2026-11-21 在独立临时工程、Windows x64/Rust 1.99.1 下，以公开固定 TEST seed 验证最小 feature 的签名、`verify_strict()`、Base64 往返及 `SigningKey`/seed 的 `ZeroizeOnDrop` trait 约束，Release 构建通过（242,688 B）；独立依赖图在线 `cargo deny` 许可证/advisory 检查通过，未命中公告。这仅验证 API/feature 可构建，不是正式签名工具、age 管道/容器或异常路径验收，也未执行 MSRV 1.92 构建；测试 seed 不具有生产密钥身份。

---

## 6. MSI 与 helper API 评审

- v1 只支持 Windows Installer 5.0 纯 per-user x64 MSI，不再保留 NSIS/per-machine/双用途候选。稳定 `UpgradeCode` + 每个稳定版 full-MSI major upgrade 的新 `ProductCode`/`PackageCode`、`MsiGetProductInfoExW` 校验的当前用户 unmanaged context、`ARPINSTALLLOCATION`、MSI/应用严格三段版本与 exe 规范路径共同构成可直接更新身份；`AssignmentType=0` 只是附加断言，不能单独排除 advertised 或 per-user managed。
- `ProductVersion` 与应用/清单/tag 无损对应，故发布版本须符合 Windows Installer 的 `major/minor ≤255`、`patch ≤65535`；不允许截断、取模或隐式第四段映射。
- 仅传 PID 存在重用/竞态；采用 `STARTUPINFOEX` + `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 只继承一个最小权限父进程句柄，并校验 creation time 与映像最终路径。由于 helper 必须知道继承句柄值，命令行只接受固定模式、128-bit 随机会话 ID及该受限句柄的规范无符号十进制值；句柄值本身不是身份信任根，不允许扩展为 PID、路径或命令。
- 本次随机会话/描述/helper/MSI 均 create-new，已有 staging 根只有通过相同安全检查才能复用；所有对象以句柄验证最终路径、ACL/owner、file ID、link count 与 reparse 属性。MSI 验证后保持拒绝写/删除共享的句柄，执行前复验，防止 TOCTOU、junction/symlink/hard-link 和路径替换。
- `msiexec.exe` 由 `GetSystemDirectoryW` 取得绝对路径并通过 `CreateProcessW(lpApplicationName=...)` 启动；无 shell/PATH、无静默/提升/远程参数。平台层不解释远程清单；helper 模式在网络初始化前分流且不调用 WinHTTP，但因它是当前 FastNote 二进制副本，产物仍包含同一 WinHTTP 平台代码。

---

## 7. 实现与发布门禁

1. 正式接入使用最终锁文件和现有 stable 执行格式/Clippy/workspace 测试、Release 构建、最新许可证/advisory 审计和第三方许可清单检查。MSRV 1.92 兼容构建在正式发布/启用验收前独立完成，可由构建环境执行，不是本机开始开发或运行应用的安装前置条件。
2. 固定合法向量及 Wycheproof/上游 validation 类恶意向量覆盖非规范 `S`、弱/非规范公钥与 `R`、错域分隔符、错公钥/消息/签名；任何路径不得调用普通 `verify()`。
3. 严格 JSON/Base64、Release/资产、网络、下载、helper、MSI 和离线 TEST 密钥语料完整执行 SET-04 §11.2；离线工具另覆盖正常和 `Result` 错误的私钥 drop 清零路径，验证异常终止不留有效输出但不保证 drop；校验或交接失败路径必须证明安装器调用次数为零，安装器自身取消/失败则只允许此前经用户确认的一次调用，不自动重试。
4. 正式 WiX MSI、双公钥、离线工具 playbook、草稿端到端 Release 与公开稳定 Release 均存在并复验后，才能把关于页入口从「待接入」切为可用。
5. 本文确认依赖方案但不授权在文档分支加入依赖或代码；实现完成后仍须由用户手工验收 Windows UI、安装窗口与升级结果，Agent 自动检查不得冒充 UI/安装验收。

---

## 8. 验收标准

| 编号 | 验收标准 |
| --- | --- |
| AC-SET-46 | 更新运行时只由 `fastnote-app` 直接依赖精确锁定、最小 features 的 dalek/sha2/base64，并始终使用 `verify_strict()`；无私钥、legacy、batch、async runtime 或独立 TLS 栈。 |
| AC-SET-47 | 正式发布/启用验收通过独立 MSRV 兼容构建、许可证/advisory、第三方许可、严格密码向量及 Release 体积/资源回归；最低版本构建不要求开发机安装 1.92，高危密码公告不以 ignore 放行。 |
| AC-SET-48 | 离线私钥只使用经固定哈希 + Sigsum 验证的官方 age 1.3.2/scrypt 容器；明文 seed 仅经匿名管道进入签名工具且不落盘，并由启用 dalek `zeroize` 与直接锁定 `zeroize 1.9.2` 的 drop 清零容器覆盖正常及 `Result` 错误路径；异常终止和 OS 副本限制明确记入离线操作门禁。 |
| AC-SET-49 | 纯 per-user MSI 身份、受限父句柄、句柄绑定 staging/MSI 及绝对系统 `msiexec` 路径共同通过伪造、reparse、hard-link、替换、重放与 PID 重用测试。 |

---

## 9. 评审依据

以下官方资料及锁定版本源码于 2026-11-21 核对；文档/元数据审查不替代正式接入测试。

- [dalek 3.0.0 `verify_strict()`](https://docs.rs/ed25519-dalek/3.0.0/ed25519_dalek/struct.VerifyingKey.html#method.verify_strict) 与 [feature 配置](https://docs.rs/crate/ed25519-dalek/3.0.0/features)。
- [Base64 0.23.1 scalar engine](https://docs.rs/base64/0.23.1/base64/engine/general_purpose/struct.GeneralPurpose.html) 与 [Cargo feature 合并规则](https://doc.rust-lang.org/cargo/reference/features.html#feature-unification)。
- [zeroize 1.9.2 保证与限制](https://docs.rs/zeroize/1.9.2/zeroize/)；[sha2 0.11.1 元数据](https://crates.io/api/v1/crates/sha2/0.11.1)。
- [官方 age v1.3.2 Release](https://github.com/FiloSottile/age/releases/tag/v1.3.2)、[该版本 SIGSUM 指引](https://github.com/FiloSottile/age/blob/v1.3.2/SIGSUM.md) 与 [scrypt 实现](https://github.com/FiloSottile/age/blob/v1.3.2/scrypt.go)。
- Microsoft：[ProductVersion 范围](https://learn.microsoft.com/en-us/windows/win32/msi/productversion)、[MsiGetProductInfoExW](https://learn.microsoft.com/en-us/windows/win32/api/msi/nf-msi-msigetproductinfoexw)、[进程句柄继承](https://learn.microsoft.com/en-us/windows/win32/procthread/inheritance)、[受限 handle list](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute)。

### 9.1 初始评审交付验证范围（2026-11-21）

- `docs/settings` 分支仅修改 Markdown 规格；tracked 差异及三个 untracked 新规格的空白检查通过，本地文档路径、新增文档/AC/错误码编号、Q-SET-11..17 关闭状态和 SET-04 章节引用检查通过。
- `scripts/test.ps1` 通过格式、Clippy、787 项现有 workspace 测试及 Debug 应用构建；独立 TEST 密码工程另通过 §5 的构建/feature/在线依赖审计。这些结果不包含正式手动更新、age/Sigsum 工具取得、MSRV 1.92、helper/MSI 安全语料或 UI/安装手工验收，不能据此启用入口。
- 未修改项目 `Cargo.toml`/`Cargo.lock` 或生产代码，未生成生产密钥、提交或推送；正式接入和发布仍须完成 §7 与 SET-04 §11.2 的全部门禁。

> **2026-11-24 版本说明澄清：** 1.92 是最低支持版本，不是本机唯一工具链要求；日常使用已验证的 stable 1.99.1，最低兼容验证单独安排。本次仅澄清相关文字，未重跑或扩大上述初始评审的验证范围，也未启用更新入口。
