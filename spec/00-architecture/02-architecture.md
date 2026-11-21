# ARCH-02 系统架构与数据流

> 文档编号：ARCH-02 ｜ 模块：00 总览与架构 ｜ 状态：In Progress ｜ 更新：2026-11-21
> 上游：[ARCH-01](01-tech-and-runtime.md) ｜ 下游：各功能模块、[ARCH-03](03-domain-model.md)、[ARCH-04](04-storage-and-data.md)

---

## 1. 目的与范围

定义 FastNote 的分层结构、模块边界、命令/查询流、跨模块一致性规则与扩展点，确保各功能模块按同一套机制实现，不出现多套任务状态或页面间不同步。

**范围内**：分层、依赖方向、服务接口职责、事件与刷新机制、错误处理、长任务、AI 扩展边界。
**范围外**：具体 SQL 与表结构（ARCH-04）、界面布局（SHELL-01）、单模块交互细节（各模块文档）。

---

## 2. 架构原则

1. **领域中心**：所有业务规则集中在 `fastnote-core`，UI 只负责展示与输入，不复制规则。
2. **单一事实来源**：SQLite 是唯一权威数据源；页面模型是只读投影，不允许长期持有可写副本。
3. **显式变更**：所有修改通过应用服务（command）执行，成功后发布领域事件；禁止 UI 直接改模型造成「界面已改、库里没改」。
4. **提示优先**：冲突/依赖/异常以提示与可视化标记呈现，不自动修改用户安排（D-17）。
5. **可替换边界**：存储、平台能力通过 trait 隔离，便于测试与未来扩展（含 AI Agent）。
6. **同步优先**：本地单用户场景下不使用最终一致性；命令返回即代表已提交。
7. **按需实例化与有界回收**：常驻服务与主窗/页面生命周期分离，遵循 [ARCH-01 §5.4–5.5](01-tech-and-runtime.md) 的 D-RES-01。冷驻留无主窗/业务模型，热驻留最多 120 秒，不能因访问过模块就永久持有其数据。

---

## 3. 分层与模块边界

```mermaid
flowchart TB
  subgraph UI["fastnote-ui（UI 线程）"]
    Pages["页面：今日/日历/计划板/小记/日记/设置"]
    Shell["外壳：导航、详情面板、Toast/Dialog"]
    VM["视图模型 + Slint Models"]
  end
  subgraph APP["fastnote-app（装配与生命周期）"]
    Ctrl["AppController：路由、入口、单实例、定时器"]
    Bus["CommandBus / QueryBus"]
    BG["后台任务：备份、导出、日期滚动"]
  end
  subgraph CORE["fastnote-core（纯领域）"]
    Services["TaskService / PlanService / NoteService / JournalService / SettingsService"]
    Rules["规则：日期、依赖、进度、排序、校验"]
    Ports["仓储 trait / Clock / EventSink"]
    DTO["读模型 DTO"]
  end
  subgraph INFRA["基础设施"]
    Store["fastnote-store：SQLite 仓储 + 迁移 + 备份"]
    Platform["fastnote-platform：托盘/悬浮球/快捷键/自启/主题"]
  end

  Pages --> Bus
  Shell --> Bus
  VM --> Pages
  Bus --> Ctrl
  Ctrl --> Services
  BG --> Services
  Services --> Rules
  Services --> Ports
  Ports -.实现.-> Store
  Ctrl --> Platform
  Services --> DTO
  DTO --> VM
```

### 3.1 各层职责

| 层 | 职责 | 禁止 |
| --- | --- | --- |
| `fastnote-ui` | Slint 页面、组件、视图模型、输入校验的前置提示、Toast/Dialog 调用 | 直接访问 SQLite；实现业务规则；跨模块缓存可变实体 |
| `fastnote-app` | 依赖装配、路由/导航、窗口与入口生命周期、命令分发、后台任务调度 | 编写领域规则；直接写 SQL |
| `fastnote-core` | 实体、不变量、校验、派生计算、服务编排、事务边界声明、事件定义 | 依赖 UI/平台/具体存储 |
| `fastnote-store` | 实现仓储 trait、SQL、迁移、备份/恢复、完整性检查 | 反向依赖 core 之外的上层 |
| `fastnote-platform` | 托盘/悬浮球/快捷键/自启/单实例/主题检测 | 持有业务状态；直接改 UI 模型 |

### 3.2 依赖规则

```text
fastnote-app → fastnote-ui → fastnote-core
     │              │              ↑
     ├────→ fastnote-platform       │
     └────→ fastnote-store ─────────┘
```

- `fastnote-core` 只定义 `Repository` trait，不引用 `rusqlite`。
- `fastnote-ui` 通过 `AppFacade`（由 app 层注入）调用命令与查询，不依赖 store。
- 平台事件经 `AppController` 转为内部事件，再由 UI 订阅。

### 3.3 资源所有权（D-RES-01）

- app 拥有常驻路由/轻量会话、确认设置、DB 命令回包、必要平台/提醒调度与资源状态机；这些对象不能强持有已经卸载的主窗/页面。
- 主窗外壳及可见页面按需挂载，模型/订阅/定时器/详情属于可回收会话。各模块声明低成本缓存白名单、容量与失效范围；大型树、列表和已保存正文不进入长期常驻层。
- 隐藏成功后仅保留主窗外壳与最近页面符合预算的低成本资源，最长 120 秒；超预算提前驱逐，期限与回收代次由 app 在既有事件循环管理，不新增常驻缓存统计线程。
- 主窗销毁不等于应用退出；DB/通知回包必须能在无主窗时处理。跨线程调用仍经事件循环，必要时更新确认状态或失效标记，不因需要显示回包而自动预建全部业务 UI。

---

## 4. 核心接口

### 4.1 应用门面

```rust
/// UI 唯一入口；由 app 层实现，内部把命令投递到 DB 工作线程。
pub trait AppFacade: Send + Sync {
    fn execute(&self, cmd: Command, on_done: Box<dyn FnOnce(Result<CommandResult, AppError>) + Send>);
    fn query(&self, query: Query, on_done: Box<dyn FnOnce(Result<QueryResult, AppError>) + Send>);
    fn subscribe(&self, handler: Box<dyn Fn(AppEvent) + Send + Sync>);
    fn platform(&self) -> &dyn PlatformFacade;
}
```

- `execute` 立刻返回；结果通过回调回到 UI 线程。
- 同一实体的写命令串行执行（DB 工作线程天然串行）。
- 命令携带 `request_id` 与 `source`（页面/入口/快捷键），便于埋点与刷新范围判断（本地日志，不外发）。

### 4.2 命令与查询枚举（初始集合）

```rust
pub enum Command {
    // 任务
    CreateTask(CreateTask),
    UpdateTask(UpdateTask),
    SetTaskStatus { id: TaskId, status: TaskStatus },
    MoveTask(MoveTask),
    DeleteTask { id: TaskId, cascade: bool },
    ReorderTasks { parent: Option<TaskId>, ordered: Vec<TaskId> },
    AddDependency { task: TaskId, depends_on: TaskId },
    RemoveDependency { task: TaskId, depends_on: TaskId },
    // 计划/阶段
    CreatePlan(CreatePlan),
    UpdatePlan(UpdatePlan),
    ArchivePlan(PlanId),
    UnarchivePlan(PlanId),
    DeletePlan(PlanId),
    CreateStage(CreateStage),
    UpdateStage(UpdateStage),
    DeleteStage { id: TaskId, move_tasks_to_root: bool },
    // 小记/日记
    CreateNote { content: String },
    UpdateNote { id: NoteId, content: String },
    DeleteNote(NoteId),
    ConvertNoteToTask { note: NoteId, title: String, start_date: Option<NaiveDate>, due_date: Option<NaiveDate> }, // D-NOTE-01：标题手填，日期默认空
    UnlinkNoteTask(NoteId),
    SaveJournal { date: NaiveDate, content: String },
    DeleteJournal(NaiveDate),
    // 提醒：owner 为 Task(TaskId) 或 Note(NoteId)
    UpsertReminder(UpsertReminder),
    PauseReminder(ReminderId),
    ResumeReminder(ReminderId),
    DeleteReminder(ReminderId),
    DispatchDueReminders { now: DateTime<Utc> }, // 内部命令，非 UI 主动调用
    // 设置与数据
    UpdateSettings(Vec<(SettingKey, SettingValue)>),
    CreateBackup { dest: PathBuf },
    RestoreBackup { source: PathBuf },
    ExportData { dest: PathBuf },
    ImportData { source: PathBuf, mode: ImportMode },
}

pub enum Query {
    Today { date: NaiveDate, limit_per_section: Option<u32> },
    CalendarMonth { year: i32, month: u32 },
    CalendarWeek { anchor: NaiveDate }, // 按 appearance.week_starts_on 归一到所在周
    ReminderFor { owner: ReminderOwner },
    NotificationStatus,
    DayAgenda { date: NaiveDate },
    TaskDetail(TaskId),
    TaskChildren { parent: TaskId },
    DependencyCandidates { plan_id: PlanId, task_id: TaskId },
    PlanList { archived: bool },
    PlanDetail(PlanId),
    NoteList { offset: usize, limit: usize },
    NoteDetail { id: NoteId },
    Journal { date: NaiveDate },
    JournalMonth { year: i32, month: u32 },
    Settings,
    StorageInfo,
}
```

> **设计决策 D-19：** 命令/查询采用枚举而非每个服务一个 trait 对象。枚举让 UI 与后台线程的边界显式、易于序列化调试，也便于未来 Agent 通过同一命令层提交「变更提案」。

> **接口子集：** 任务创建、字段补丁、三态、删除与 Today/TaskDetail 查询，详见 TODAY-01；D-TODAY-09 替代原四态和八组。Today 查询携带四区独立的会话加载上限（初始 200、最大 1000）；状态命令可携带明确确认标记，需警告确认时不写入且不发事件。任务/设置共用一个有界通道和同一 SQLite 连接。除明确 Today/Calendar/Plan/Detail 事件外，任务变化发 `TaskScope::All`，避免前置完成/删除后其他已打开详情的阻塞或子任务计数不刷新。

### 4.3 结果与事件

```rust
pub struct CommandResult {
    pub affected_tasks: Vec<TaskId>,
    pub affected_plans: Vec<PlanId>,
    pub message: Option<UiMessage>, // 成功提示（可选）
}

pub enum AppEvent {
    TasksChanged { scope: TaskScope, affected: Vec<TaskId> },
    PlansChanged,
    PlanTreeChanged { plan_id: PlanId },
    NotesChanged,
    RemindersChanged { owners: Vec<ReminderOwner> },
    NotificationStateChanged,
    JournalChanged { date: NaiveDate },
    TodayChanged { date: NaiveDate },   // 本地日期跨日
    SettingsChanged { keys: Vec<SettingKey> },
    EntryStateChanged { mode: EntryMode, visible: bool },
    HotkeyStateChanged { registration: HotkeyRegistration },
    ThemeChanged { theme: ThemeMode, effective: EffectiveTheme },
    DataTaskProgress { id: u64, kind: DataTaskKind, phase: DataPhase, percent: u8, cancelable: bool },
    DataTaskCommitting { id: u64, kind: DataTaskKind },
    DataTaskFinished { id: u64, result: Result<DataOutcome, AppError> },
}
```

- 事件只表示「什么变了」；可见相关页面重新查询受影响范围，不做实体增量合并。隐藏/未挂载/已卸载页面只记录失效，进入页面时再查，不为了广播即时重建所有模型（D-RES-01）。
- `TaskScope`：`Today` / `Calendar` / `Plan(PlanId)` / `Detail(TaskId)` / `All`，用于避免无关刷新。
- **一次任务变更可以广播多条 `TasksChanged`**。例如修改一个属于计划 P 的任务日期：同时发出 `scope=Today`、`scope=Calendar`、`scope=Plan(P)`；各页面只处理与自己相关的 scope，不得假设一条事件覆盖全部影响面。服务层负责计算影响范围，UI 不自行推断。

---

### 4.4 提醒调度边界（v0.2）

`ReminderService` 属于 core，规则与去重账本写入仍走 DB worker；app 层的 `ReminderScheduler` 用最近到期计时器与 ≤30s 的恢复校验触发内部 `DispatchDueReminders`。提交领取记录后才交平台适配器投递，不在数据库事务内等待系统通知。平台回调只返回投递结果/点击目标，由 app 层校验 owner 存在后导航，不带正文入日志。

启动、唤醒检查最近 24 小时错过的 occurrence 并汇总，不把每条补发成独立系统通知。恢复/导入和退出必须暂停 dispatcher；恢复/导入重基线而非补历史。详情和接口载荷由 [REM-01](../11-reminders/01-reminders-and-notifications.md) 定义。`RemindersChanged` 刷新相应任务详情/小记铃铛与调度器；完成/归档/删除/跨计划移动必须事务内维护提醒资格。

## 5. 跨模块一致性

### 5.1 刷新矩阵

表中「刷新」表示可见相关页面查询新快照；隐藏/未挂载页面只失效，重开时按当前路由查询。关闭被删除对象的详情也不得因此创建隐藏主窗。

| 变更 | 今日任务 | 日历 | 计划板 | 任务详情 | 日记回顾 | 小记 |
| --- | --- | --- | --- | --- | --- | --- |
| 任务标题/描述/优先级 | 刷新 | 刷新 | 刷新 | 刷新 | — | — |
| 任务状态 | 刷新 | 刷新 | 刷新（进度/健康度） | 刷新 | 若在看当日则刷新 | — |
| 任务开始/完成日期 | 刷新 | 刷新 | 刷新（冲突检查） | 刷新 | 刷新 | — |
| 任务移动（父/阶段/计划） | 刷新 | 刷新 | 刷新（两棵树） | 刷新 | — | — |
| 任务删除 | 刷新 | 刷新 | 刷新 | 关闭面板 | 刷新 | — |
| 依赖新增/删除 | 刷新标记 | — | 刷新（问题列表） | 刷新 | — | — |
| 计划归档/恢复 | 刷新（移入/移出） | 刷新 | 刷新列表 | 若指向该计划任务则关闭或只读 | — | — |
| 计划日期变更 | — | 刷新冲突标记 | 刷新健康度 | — | — | — |
| 小记转任务 | 刷新（新任务出现在未安排） | — | — | — | — | 刷新关联 |
| 设置变更 | 按设置项刷新显示偏好 | 周起始日/显示偏好 | — | — | — | — |

### 5.2 一致性规则

1. 页面不得在本地保留「待同步队列」；命令失败时恢复为库中值并提示。
2. 写命令返回后，UI 必须等待 `TasksChanged/PlanTreeChanged` 事件再刷新，避免读到旧快照。
3. 详情面板打开时，若实体被删除，面板关闭并 Toast「任务已删除」。
4. 同一任务在多个页面展示的派生状态（逾期/阻塞/进度）必须由同一 core 函数计算，禁止页面各自判断。
5. 归档计划的任务在今日/日历查询中默认排除；日记回顾查询保留（D-09）。
6. 任务树移动在一个事务内完成；对子树的全量 `plan_id` 更新属于同一事务。
7. 隐藏缓存遇到跨日/时区、确认设置或数据库变更，只失效而不持续重查。重开不能把失效快照作为已确认可编辑状态；合法编辑草稿与只读缓存分开，刷新不能覆盖未保存输入。

---

## 6. 路由与页面状态

```rust
pub enum Route {
    Today,
    Calendar { selected: NaiveDate },
    Notes { selected: Option<NoteId> },
    Journal { date: NaiveDate },
    PlanList { tab: PlanTab },
    PlanDetail { plan_id: PlanId, focus: Option<TaskId> },
    Settings { section: SettingsSection },
}
```

- 新进程的初始路由为 `Today`；主窗热缓存到期/提前回收不重置应用路由，悬浮球左键重开恢复会话路由，显式菜单跳转仍采用原参数规则。
- 路由状态由 `AppController` 持有；切换/回收只保留有界轻量会话（滚动锚点、选中日期/ID、折叠和分页），不以保留状态为由长期持有完整列表、树和正文。
- 可见页面查询参数变化 → 发起新查询；隐藏页面只失效。旧响应除 `request_id` 外还须通过页面代次/挂载校验，不能在卸载后重新填充模型。
- 任务详情是全局覆盖层（overlay/drawer），不改变路由；关闭后回到原页面。

**详情面板状态**

```rust
pub struct DetailPanelState {
    pub target: DetailTarget,       // Task(TaskId) / Plan(PlanId)
    pub mode: DetailMode,           // View / Edit / Create
    pub return_focus: Option<UiFocus>,
}
```

- 同一时刻最多一个详情面板；打开新目标时替换。
- Esc 关闭；关闭前若有未提交的标题编辑，失焦即提交（不弹保存框）。

---

## 7. 错误处理与提示映射

```rust
pub enum AppError {
    Validation { code: ErrorCode, field: Option<Field>, detail: Option<String> },
    NotFound { entity: EntityKind, id: String },
    Conflict { code: ErrorCode, related: Vec<String> },
    Storage { code: StorageErrorCode, log_id: String },
    Platform { code: PlatformErrorCode, detail: String },
    Cancelled,
}
```

| 类别 | UI 呈现 | 示例 |
| --- | --- | --- |
| Validation | 字段下方 inline 错误，保留输入 | 标题为空、开始日期晚于完成日期 |
| Conflict（可继续） | 非阻塞确认/提示，用户可选择继续 | 前置任务未完成即开始、日期越出计划范围 |
| Conflict（阻断） | 弹窗说明原因，不落库 | 依赖成环、移动到自身子节点、计划未归档即删除 |
| NotFound | Toast + 刷新/关闭面板 | 任务已被删除 |
| Storage | 页面横幅 + 重试入口 + 日志 ID | 磁盘满、数据库只读 |
| Platform | 设置项 inline 错误 + 恢复原值；离页后失败使用全局 Toast | 快捷键被占用、自启注册失败 |

- 内部错误详情只写日志；界面显示可执行的中文文案。
- 每个错误码对应固定文案键，集中在 `fastnote-ui` 文案表。

---

## 8. 长任务与取消

| 任务 | 线程 | 进度 | 取消语义 |
| --- | --- | --- | --- |
| 创建备份 | DB worker / 短任务线程 | 分阶段（准备/复制/校验） | 取消后删除未完成临时文件 |
| 恢复备份 | 短任务线程 + 重启 | 分阶段 | 校验完成前可取消；替换数据库后不可取消 |
| 迁移手动备份目录 | 短任务线程 | 按文件计数 | 更新目录设置和删除源文件前可取消；提交后不可取消 |
| 导出 `.fnzip` | 短任务线程 | 按实体/文档/图片计数 | 最终原子重命名前可取消并删除临时文件 |
| 导入 `.fnzip` | DB worker / 短任务线程 + 重启 | 分阶段 | 原子替换前可取消；提交后不可取消 |
| 数据库迁移 | DB worker | 无 | 不可取消；失败回滚并保留备份 |
| 手动检查/下载更新 | 独立短任务线程 | 请求阶段/下载字节/校验 | 用户点击才创建；检查与下载均可取消，无自动重试；安装交接后不可取消 |

- 手动备份、目录迁移、导出、导入、恢复共用一个全局数据任务槽位，同一时刻最多运行一个；第二个请求直接说明当前任务及其阶段，不排队暗中执行。自动/预迁移安全备份也必须等待槽位安全空闲。
- 进度通过 `DataTaskProgress` 事件推送到全局任务状态。手动备份和导出可在离开设置页后继续，外壳显示可重新打开详情的全局进度提示；可取消阶段提供取消操作。
- 导入、恢复、目录迁移在最终提交前可取消；提交开始后标记 `committing`，禁用取消、应用退出及其它数据任务，直到完成、失败恢复或自动重启交接。
- 业务页面在只读阶段可继续使用；需要暂停写入或已进入提交的任务必须显式显示受限状态，不静默丢弃写命令。
- 任务完成或失败后即使设置页已离开/卸载，也用全局 Toast 通知结果；错误详情在对应数据页重新打开后可查看。
- 更新任务不占 DATA 全局任务槽位，但自身同一时刻最多一个；安装交接须等待数据任务离开 `committing`、冲刷草稿并停止新写入。主程序退出后只由 SET-04 的一次性 helper 离线复验和启动可见 MSI，不打开业务数据库、不联网、不形成常驻 updater。

---

## 9. 为 AI Agent 预留的边界（第一版不实现）

第一版**不实现** MCP、LLM 调用、自动执行，只保证结构可扩展：

1. **只读查询层**：`Query` 已覆盖今日、计划详情、任务树、进度、依赖；未来 Agent 可直接复用。
2. **变更提案层**：所有写操作是显式 `Command`，未来可构造 `ChangeProposal { commands, rationale, risks }`，先展示 diff，用户确认后执行。
3. **批量操作约束**：涉及删除、批量改期、计划重构的命令必须支持「预演（dry-run）」；当前由服务层统一走事务，可在未来加 `preview()`。
4. **依赖语义**：依赖只提示不锁定（D-17），Agent 不得默认绕过提示；若用户确认提前开始，命令需记录 `override_reason`（未来字段，v1 不加表）。
5. **授权边界**：未来 Agent 以本地只读连接或 `Query` 接口访问，不直接连接数据库文件。
6. **不改核心结构**：Agent 能力不得要求改变「计划—阶段—任务」模型或页面组织。

> **已确认（2026-10-26）Q-02：** 未来 Agent 是否需要独立的审计日志（记录谁发起了哪次批量修改）。当前默认：v1 不建审计表；未来通过 `Command` 携带 `source` 字段扩展。

---

## 10. 可测试性与可观测性

- `fastnote-core` 的服务可注入内存仓储与固定 `Clock`，覆盖跨日、跨时区、逾期、进度、依赖规则。
- `fastnote-store` 使用临时目录 + 真实 SQLite 做集成测试，覆盖迁移、事务回滚、并发读、备份恢复。
- UI 通过视图模型测试（无渲染）覆盖状态映射；关键页面做 Slint 渲染冒烟。
- 日志包含：启动耗时、DB 迁移版本、命令耗时（>50ms 记 warn）、长任务进度、平台注册结果；不包含正文。

---

## 11. 验收标准

| 编号 | 验收标准 |
| --- | --- |
| AC-ARCH-09 | 任一页面修改任务后，可见相关页面在 200ms 内展示一致结果；隐藏/未挂载页面失效，重开仅加载当前所需新快照，不为同步预建全部页面（D-RES-01）。 |
| AC-ARCH-10 | UI 层不存在直接 SQL 或直接改仓储的调用（CI 架构检查/代码评审）。 |
| AC-ARCH-11 | 删除正在详情面板展示的任务，面板自动关闭且无崩溃。 |
| AC-ARCH-12 | 命令失败时界面回滚到数据库值，并给出可读错误，不出现半更新。 |
| AC-ARCH-13 | 长任务可取消，取消后无临时文件残留、无半份导入数据。 |
| AC-ARCH-14 | 归档计划后，其任务从今日/日历消失，日记历史回顾仍可见。 |
| AC-ARCH-15 | 新增一个查询/命令不需要修改其他模块的实现，只需扩展枚举与分发。 |

---

## 12. 待确认问题

以下为本文件中所有未决问题的索引（正文见对应章节）：

| 编号 | 位置 | 问题摘要 | 当前默认处理 |
| --- | --- | --- | --- |
| Q-02 | §9 | 未来 AI Agent 是否需要独立审计日志 | v1 不建审计表；`Command` 预留 `source` 字段 |
