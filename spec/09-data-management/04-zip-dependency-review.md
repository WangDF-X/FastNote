# DATA-04 ZIP 依赖技术评审

> 文档编号：DATA-04 ｜ 模块：09 数据管理 ｜ 状态：Confirmed（Q-DATA-25 已关闭） ｜ 更新日期：2026-11-24
> 上游：[DATA-03](03-import-export.md)、[ARCH-01](../00-architecture/01-tech-and-runtime.md) ｜ 下游：`.fnzip` 实现、[QA-03](../10-quality/03-test-strategy.md)

---

## 1. 结论

> **内存策略更新（2026-11-24，Q-DATA-25 已关闭）：** 用户确认导入导出期间的正常内存增长不是产品阻塞，取消原 256 MB 活动峰值及目录元数据必须与条目数无关的要求。允许 `rawzip` 的常规文件型 writer 在任务期间累计 `files: Vec<FileHeader>` 与 `file_names: Vec<u8>`，不采用磁盘后备中央目录，也不为固定峰值增加复杂的目录落盘方案。任务结束必须释放归档与校验对象，不长期占用常驻状态；普通常驻内存目标、§4 输入安全上限及其余验收门禁不变。正式 ZIP 依赖和完整导入导出仍未接入，本次仅解除内存门禁。

Q-DATA-24 已关闭：`.fnzip` 使用同步 `rawzip = 0.5.2` 处理 ZIP 容器，使用项目锁文件中已有的 `flate2 = 1.1.10`、纯 Rust `rust_backend` 处理 Deflate。实现时精确锁定版本，不引入 async runtime、系统压缩库、加密、网络或这两项之外的新 crate。

依赖应由承载归档读写实现的 crate 直接声明；按当前 ARCH-02 职责，ZIP 容器适配器与依赖放在 `fastnote-store`，`fastnote-app` 只负责任务编排，`fastnote-core`/`fastnote-ui` 不引用第三方 ZIP 类型。正式加入 `Cargo.toml` 和 `Cargo.lock` 留到 DATA-03 实现分支，本评审分支只确认方案。

```toml
rawzip = "=0.5.2"
flate2 = { version = "=1.1.10", default-features = false, features = ["rust_backend"] }
```

`.fnzip format_version=1` 只允许 `Store` 与 `Deflate`；导出默认使用 Deflate 常规压缩级别。图片已经是 PNG/JPEG，允许按实现量测选择 `Store`，但导入两种方法都必须支持。其它压缩方法、加密条目、多卷 ZIP 和嵌套归档一律拒绝，不做自动降级。

---

## 2. 候选比较

| 候选 | 结论 | 评审摘要 |
| --- | --- | --- |
| `rawzip 0.5.2` + `flate2 1.1.10` | **采用** | 同步；`rawzip` MIT、MSRV 1.85、零运行时依赖并 `forbid(unsafe_code)`；流式目录遍历和条目读写适合显式安全策略。 |
| `zip 9.8.1` 最小 features | 不采用 | MIT、MSRV 1.89 且生态成熟，但即使关闭默认 features 仍增加更多常驻依赖和代码；高层 `extract` 不符合本项目白名单导入方式。 |
| `async_zip 0.0.19` | 不采用 | 异步 API 与 ARCH-01 禁止 Tokio/async runtime 的线程模型冲突，0.x API 也没有带来本地文件任务所需收益。 |
| `rc-zip 5.4.1` | 不采用 | 当前核心定位为 ZIP 读取；完整导出仍需第二套 writer，不适合单一往返格式。 |
| 手写 ZIP / PowerShell / 系统 Shell API | 不采用 | 重复实现复杂二进制格式，或依赖外部组件；难以稳定执行跨平台格式、安全限制和单元测试。 |

### 2.1 体积与依赖量测

2026-11-21 在 Windows x64、Rust 1.99.1、`opt-level=3`、thin LTO、`panic=abort`、strip 的最小往返程序中：

| 构建 | Release EXE | 相对空程序 |
| --- | ---: | ---: |
| 空程序 | 119,296 B | — |
| `rawzip` + `flate2/rust_backend` | 222,720 B | +103,424 B |
| `zip` 最小 Deflate | 413,184 B | +293,888 B |

该数字只用于同配置候选比较，不是最终 FastNote EXE 增量承诺；LTO、既有依赖复用和实际调用路径会改变结果。`rawzip` 本身无运行时依赖；试验图只有 `rawzip`、`flate2`、`miniz_oxide`、`crc32fast`、`adler2`、`simd-adler32`、`cfg-if`，其中除 `rawzip` 外均已在当前 `Cargo.lock` 中。

---

## 3. 许可证、MSRV 与维护

- `rawzip 0.5.2`：MIT，MSRV 1.85，Rust 2024 edition；兼容项目 MSRV 1.92 和 `GPL-3.0-only` 分发。
- `flate2 1.1.10`：MIT OR Apache-2.0，MSRV 1.67；`rust_backend` 使用纯 Rust `miniz_oxide`，不链接系统 zlib。
- 两项均无网络、遥测、WebView 或 async runtime 能力；不改变“业务数据纯本地”边界。
- 试验依赖图通过当前 `deny.toml` 的许可证规则；使用本地 RustSec 快照执行 `cargo deny --offline --features rawbench check advisories` 通过。在线 advisory database 刷新因当次 GitHub 连接重置未完成，因此该结果不是最新漏洞审计；正式接入仍必须联网运行当日 `cargo deny check licenses advisories`，不得以本次快照替代发布审计。
- `rawzip` 当前反向依赖和维护群体小于 `zip`；因此用内部 `FnzipArchiveReader/Writer` 适配层隔离 API，禁止领域层和 UI 直接引用第三方类型。升级按独立依赖 PR 执行固定样例、恶意语料和往返回归。

---

## 4. `.fnzip` 安全与资源边界

所有容量均按字节计；1 MB = 1,000,000 B，1 MiB = 1,048,576 B，1 GiB = 1,073,741,824 B。

| 项目 | v1 上限/规则 |
| --- | --- |
| 输入 `.fnzip` 文件 | ≤ 1 GiB |
| ZIP 条目数 | ≤ 1,200,000（包含显式目录项） |
| 全部条目声明解压量与实际读取量 | 分别累计，均 ≤ 2 GiB |
| 单个 JSON | ≤ 64 MiB |
| 全部 JSON | ≤ 256 MiB |
| 单个 Markdown | ≤ 64 KiB，随后仍按领域 20,000/10,000 Unicode 字符上限验证 |
| 单张图片 | ≤ `MAX_JOURNAL_ATTACHMENT_BYTES`（当前 10 MiB）；格式、像素及单日日记数量继续遵循 DIARY-01，UI 可继续显示简写“10 MB” |
| 单个归档路径 | 有效 UTF-8，≤ 4,096 B；组件和业务层级继续遵循 manifest/领域规则 |
| Deflate 压缩比 | 每条 `uncompressed/compressed ≤ 1032:1`；0 B 压缩数据只能对应 0 B 输出 |
| 临时/目标磁盘空间 | 开始写入前须有 `预计实际输出 + 临时数据库/归档 + 256 MiB`；执行中任何写满都安全失败 |

本次取消的是进程任务峰值的 **256 MB 内存门槛**，不是上表的 **全部 JSON 256 MiB 上限**或**磁盘 256 MiB 预留**；这两项以及归档、解压量、条目数、单项限制均保持不变。

以上是安全资源门槛，不替代 manifest 数量、数据库设计上限和字段级约束。任何整数求和/乘法使用 checked arithmetic；声明值只用于提前拒绝，禁止按不可信解压大小直接预分配。每个 payload reader 外层再加 `Take(该条目类型上限 + 1)`，按实际读取字节计数，超过即停止；未知/未引用条目在读取 payload 前即拒绝。

### 4.1 目录与条目验证

导入必须先完整扫描中央目录，再读取 payload：

1. EOCD 与 ZIP64 EOCD/locator 必须自洽且位于预期尾部；中央目录偏移、长度和实际遍历边界必须一致。实际条目数必须等于声明值并在上限内；解析错误不得跳过后继续。
2. 路径必须是规范 UTF-8、使用 `/`，拒绝空路径、NUL/C0 控制字符、反斜杠、盘符、UNC、绝对路径、`.`、`..`、重复分隔符、尾随空格/句点、Windows 保留设备名及组件中的 `< > : " | ? *`；规范化结果必须与原路径完全相同，不能静默改名后接受。
3. 路径按 Unicode NFC、Windows ordinal 不区分大小写及去除组件尾部空格/句点后的比较键检测冲突；任意两个文件/目录键冲突、同一路径重复、文件与目录前缀冲突均拒绝。Windows v1 使用现有 Windows Globalization API 完成 NFC，并复用 `CompareStringOrdinal(ignore_case=true)`；系统调用失败时保守拒绝，不为此新增 Unicode crate。
4. 只允许普通文件和显式目录；拒绝符号链接、junction/reparse、设备、FIFO 等特殊条目。不得恢复归档权限、只读位或时间戳。
5. 拒绝加密、强加密、masked header、多卷、归档前缀/后缀数据、非 Store/Deflate、重叠压缩数据区和嵌套 `.zip`/`.fnzip` payload。
6. 中央目录与本地文件头的路径、压缩方法、加密/descriptor 标志必须一致；CRC32 与实际解压字节数必须验证成功。
7. `manifest.json` 必须唯一且位于根目录；归档白名单以 manifest 引用和 DATA-03 固定结构为准，未引用文件、缺失文件和未知顶层项全部拒绝。

不得把任何第三方“extract all”方法当作安全边界。FastNote 逐条读取，并直接流式写入受控临时数据库/验证器；不把归档展开到用户选择目录，也不把整个归档、全部图片或 2 GiB payload 放入内存。缓冲区目标 64 KiB，单个 JSON/Markdown 只在各自上限内物化。

目录扫描允许在任务期间使用内存集合保存路径比较键、中央目录/本地头位置、压缩数据区间和 manifest 引用；这些元数据可随实际条目数和路径字节数增长，不再强制建立临时 SQLite 目录校验库或其它磁盘后备目录。增长必须基于逐条核验后的实际数据，持续执行 §4 的数量和长度限制，禁止按未校验的声明条目数或大小直接预分配。重复路径、文件/目录前缀及数据区间冲突仍须完整检测；成功、取消或失败后释放校验集合，不将其保留为常驻缓存。

---

## 5. 导出策略

- 导出前按一致性快照计算条目数与未压缩字节数；超过 1,200,000 条或 2 GiB 时拒绝开始。由于压缩后大小无法精确预知，写入临时文件期间同时计数，超过 1 GiB 立即安全失败并删除临时文件，保证 FastNote 不生成自身无法导入的包。
- 使用文件型 writer 流式写入同目录临时文件；逐条完成后显式 `finish`、flush/sync、重新打开执行同一目录扫描与 CRC/数量校验，成功才原子重命名。
- 使用已选库的常规目录写入方式，接受任务期间中央目录元数据与文件名累计；不增加磁盘后备中央目录。不允许跳过失败或未完成的条目继续生成归档；任一条目失败都终止整个导出并清理临时文件。
- 写出路径只来自已校验的 manifest 映射；固定 UTF-8 和 `/`，不写 symlink、权限、扩展属性、注释、加密或任意 extra field。
- 不启用并行压缩或额外线程池。全局数据任务槽位中的单个短任务线程顺序压缩，不为取消内存峰值门槛而改变线程模型；对大条目每处理一个 64 KiB 块、对小条目在条目边界检查取消，取消后删除临时文件并释放归档与校验对象。
- 对未来正式格式的支持以 `format_version` 转换器为准；不得因为 ZIP 库能读取更多算法而扩大 `.fnzip` 格式。

---

## 6. 实现与测试门禁

1. 内部适配层必须有固定合法样例和恶意样例：Zip Slip、绝对/UNC/盘符、反斜杠、NUL/控制字符、Windows 保留名/非法字符、非 UTF-8、重复/大小写/NFC 冲突、文件目录前缀冲突、symlink/reparse、双头不一致、重叠数据、错误 CRC/大小、条目数不一致、加密、未知算法、超限与高压缩比。
2. 边界测试覆盖每个上限的 `limit-1 / limit / limit+1`；声明大小与实际输出分别造假；失败必须发生在 `pre_import` 和数据库替换之前。
3. 往返测试逐字节比较 Markdown 和原图；Store 与 Deflate 都要有固定样例，Windows 资源管理器/常用 ZIP 工具至少能列出 FastNote 导出的 UTF-8 文件结构。
4. 实现 PR 记录接入前后 Release EXE、冷驻留 RSS 和 500 MiB 假数据导入/导出峰值，以及任务成功、取消、失败后的对象释放与稳定驻留趋势；不得放宽 ARCH-01 的 25 MB 安装包与普通冷/热驻留及主窗 80/130 MB 目标。长任务活动峰值仅作实测记录，不设 256 MB 或其它固定峰值门槛，也不因正常目录元数据随条目数增长而判失败；仍逐条流式处理 payload，不把整个归档、全部图片或 2 GiB payload 一次物化，任务资源不得长期留在常驻缓存中。
5. CI/提交前运行格式、Clippy、workspace 测试、Debug 构建和最新依赖审计；高危/严重 ZIP 解析公告不得加入忽略清单来放行发布。

---

## 7. 验收标准

| 编号 | 验收标准 |
| --- | --- |
| AC-DATA-35 | `.fnzip` 仅通过精确锁定的 `rawzip 0.5.2` + `flate2 1.1.10/rust_backend` 读写 Store/Deflate；无 async runtime、系统压缩库、加密或网络依赖。 |
| AC-DATA-36 | 所有路径、条目类型、头一致性、重复/冲突、压缩区重叠、CRC、实际字节数和 manifest 白名单均在备份/替换前验证；不调用通用整包解压。 |
| AC-DATA-37 | 导入和导出均执行 1 GiB 归档、2 GiB 解压总量、1,200,000 条及各单项上限；声明与实际计数都无法绕过，超限不造成大预分配、部分写入或不可回读的 FastNote 导出包。 |
| AC-DATA-38 | 正式接入通过当日依赖漏洞/许可证审计、MSRV 构建、合法往返及恶意归档语料；Release 体积、500 MiB 假数据任务峰值和结束后资源释放有实测记录。导入导出不设固定内存峰值或元数据增长门槛，不采用磁盘后备中央目录；普通常驻目标和输入安全限制保持。 |

---

## 8. 技术决策记录

| 编号 | 问题与依据 | 当前处理 |
| --- | --- | --- |
| Q-DATA-25 | 核验发现 `rawzip 0.5.2` writer 在任务期间累计中央目录记录及文件名，与原固定峰值及有界目录内存要求冲突；该问题不是平时常驻即加载全部目录，也不等于已发现内存安全漏洞。 | **已确认并关闭（2026-11-24）**。用户取消导入导出的 256 MB 固定任务峰值，接受执行期间正常元数据内存增长，不采用磁盘后备中央目录。保留 1 GiB 归档、2 GiB 解压、1,200,000 条及各单项安全限制、逐条 payload 处理和任务结束释放；普通常驻目标不变。仅解除内存门禁，不代表已新增 ZIP 依赖、实现功能或通过其余发布验收。 |
