# ARCH-04 数据存储与配置项

> 文档编号：ARCH-04 ｜ 模块：00 总览与架构 ｜ 状态：In Progress ｜ 更新：2026-11-24
> 上游：[ARCH-01](01-tech-and-runtime.md)、[ARCH-03](03-domain-model.md) ｜ 下游：[09-data-management](../09-data-management/)、[08-settings](../08-settings/)

> **主题扩展门禁（2026-11-22）：** [THEME-01](../12-themes/theme_system_spec.md) v1.1 仍为 Draft。用户已确认设计方向并授权文档对齐，下面新增的主题风格键/恢复规则只是待最终确认的规格增补；不得仅凭本文的 In Progress 状态开始七主题正式代码。已有配置键和功能状态不变，本次不修改数据库、schema 或实现。

---

## 1. 目的与范围

定义 SQLite 数据库文件、表结构、索引、迁移、事务策略、备份格式以及全部用户配置项（键、类型、默认值、归属模块）。开发不得在本文之外新增表或配置键，除非先更新本文。

**范围内**：物理存储、DDL、迁移、连接参数、配置项注册表、数据文件布局、完整性策略。
**范围外**：业务规则（ARCH-03）、备份/恢复的用户流程（DATA-02）、导入导出文件格式（DATA-03）、界面字段（各模块）。

---

## 2. 存储选型与文件布局

### 2.1 选型结论

| 方案 | 结论 | 理由 |
| --- | --- | --- |
| **SQLite（选用）** | `rusqlite` + WAL，单文件 | 任务树/日期范围/依赖查询方便；事务与崩溃恢复成熟；单文件便于备份；无服务进程。 |
| JSON 单文件 | 否 | 每次写入需全量序列化，数据量增大后卡顿；崩溃可能截断文件。 |
| 嵌入式 KV（sled/redb） | 否 | 日期范围、聚合统计需自行建索引，开发成本高。 |

- 使用 `bundled` 特性编入 SQLite，避免依赖系统库版本。
- 主库单文件 `fastnote.db`，WAL 模式产生 `-wal`、`-shm` 伴生文件。

### 2.2 数据目录

| 平台 | 数据目录 | 日志目录 | 手动备份默认目录 |
| --- | --- | --- | --- |
| Windows | `%LOCALAPPDATA%\FastNote\` | 数据目录下 `logs\` | `%USERPROFILE%\Documents\FastNote\Backups\` |
| macOS | `~/Library/Application Support/FastNote/` | `~/Library/Logs/FastNote/` | `~/Documents/FastNote/Backups/` |
| Linux | `$XDG_DATA_HOME/fastnote/`（缺省 `~/.local/share/fastnote/`） | 数据目录下 `logs/` | `~/Documents/FastNote/Backups/` |

```text
<data_dir>/
├── fastnote.db            # 主数据库
├── fastnote.db-wal        # WAL（运行时存在）
├── fastnote.db-shm        # 共享内存（运行时存在）
├── backups/               # 应用管理的唯一备份槽位（不可改到外部）
│   └── fastnote-managed.fnsbackup
└── logs/
    └── fastnote.log.2026-10-23
```

- 日记图片以 BLOB 存入主数据库（`journal_attachments` / `journal_attachment_data`），数据目录不额外存放附件文件；图片占用计入数据库体积。
- 卸载应用**不删除**用户数据；文档与卸载提示需说明。
- 用户可在设置中查看并打开数据目录（DATA-01）。

---

## 3. 连接与事务

### 3.1 连接参数（每次打开连接执行）

```sql
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA busy_timeout = 5000;
PRAGMA temp_store = MEMORY;
PRAGMA wal_autocheckpoint = 1000;
```

| 参数 | 取舍 |
| --- | --- |
| `WAL` | 读写不互斥；崩溃恢复能力强；代价是额外两个文件。 |
| `NORMAL` | 应用崩溃不丢已提交事务；极端断电可能丢失最近事务但不损坏数据库。换成 `FULL` 会显著增加每次输入自动保存的 fsync 开销。 |
| `foreign_keys=ON` | 依赖删除、计划级联、笔记关联依赖外键；必须每连接开启。 |
| `busy_timeout=5000` | 单写线程下几乎不会触发；为外部工具（备份/查看器）占用留余量。 |

### 3.2 事务策略

1. 写事务使用 `BEGIN IMMEDIATE`，避免读事务升级写锁时的 `SQLITE_BUSY`。
2. 一个用户命令 = 一个事务；成功后统一提交，失败 `ROLLBACK`。
3. 任务树移动、计划级联删除、导入等涉及多表的操作必须在单事务内完成。
4. 只读查询不显式开事务（SQLite 隐式快照），一次查询内保持一致性。
5. 禁止在事务内调用 UI 回调或阻塞等待；事件在提交成功后发布。
6. WAL checkpoint：退出时 `wal_checkpoint(TRUNCATE)`；备份前由 SQLite Backup API 处理，不手动复制文件。

### 3.3 仓储接口（core 定义，store 实现）

```rust
pub trait Repositories {
    fn plans(&self) -> &dyn PlanRepository;
    fn tasks(&self) -> &dyn TaskRepository;
    fn dependencies(&self) -> &dyn DependencyRepository;
    fn notes(&self) -> &dyn NoteRepository;
    fn journals(&self) -> &dyn JournalRepository;
    fn settings(&self) -> &dyn SettingsRepository;
}

pub trait Store: Send + Sync {
    fn read<T>(&self, f: impl FnOnce(&dyn Repositories) -> Result<T>) -> Result<T>;
    fn write<T>(&self, f: impl FnOnce(&mut dyn Repositories) -> Result<T>) -> Result<T>;
    fn backup_to(&self, dest: &Path) -> Result<BackupInfo>;
    fn inspect_backup(&self, source: &Path) -> Result<BackupInspection>;
    fn restore_from(&self, source: &Path) -> Result<RestoreReport>;
    fn integrity_check(&self, full: bool) -> Result<IntegrityReport>;
}
```

- `write` 内部负责事务、`updated_at` 之外的业务时间由服务层传入。
- 仓储方法只做持久化，不含业务判断；复杂读模型由 store 的 Query 实现组装。

---

## 4. 数据库 Schema（当前 v6）

> 日期列为 `TEXT`，格式 `YYYY-MM-DD`；任务本地时分为可空 `HH:MM`；审计时间戳为 RFC 3339 UTC（`YYYY-MM-DDTHH:MM:SSZ`）；ID 为 UUIDv7 小写字符串。v1/v2 迁移脚本保持不变，v3 只追加任务时分字段。

### 4.1 元数据

```sql
CREATE TABLE app_meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
-- 预置：app_id = "fastnote"，created_at，first_run_at，app_version，
--       data_revision，managed_backup_revision，managed_backup_at，managed_backup_kind，
--       managed_routine_day，managed_backup_notice_day

CREATE TABLE schema_migrations (
    version     INTEGER PRIMARY KEY,
    applied_at  TEXT NOT NULL,
    app_version TEXT NOT NULL
);
```

`schema_version` 同时写入 `PRAGMA user_version`，用于快速判断；`schema_migrations` 用于审计。

- `data_revision` 是从 0 开始的单调整数，每个成功提交的业务或设置写事务在同一事务内加一；备份元数据自身的更新不递增。常规自动备份据此判断是否存在新提交，不依赖文件大小或修改时间。
- `managed_backup_revision/at/kind` 只在应用管理槽位成功校验并替换后更新；创建失败不得推进标记。恢复后的数据库需重写为当前 `pre_restore` 槽位信息。
- `managed_routine_day` 记录最近一次成功常规备份的设备本地自然日；安全备份不清除它。`managed_backup_notice_day` 记录已主动提示自动备份失败的本地日期（写入本身失败时以本进程内日期兜底）。两者是备份运行状态，不是用户配置，不递增 `data_revision`，不新增表或 Schema 版本。
- 恢复临时库继承当前设备这两个运行状态，`data_revision` 至少提升到恢复前修订加一，再登记当前 `pre_restore` 槽位信息；不能因恢复了低修订的旧库而连续漏掉后续已提交写入。

### 4.2 计划

```sql
CREATE TABLE plans (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 100),
    description     TEXT NOT NULL DEFAULT '',
    start_date      TEXT CHECK (start_date IS NULL OR length(start_date) = 10),
    target_end_date TEXT CHECK (target_end_date IS NULL OR length(target_end_date) = 10),
    status          TEXT NOT NULL DEFAULT 'active'
                    CHECK (status IN ('active', 'archived')),
    sort_order      INTEGER NOT NULL DEFAULT 0,
    archived_at     TEXT,
    created_at      TEXT NOT NULL,
    updated_at      TEXT NOT NULL,
    CHECK (start_date IS NULL OR target_end_date IS NULL
           OR start_date <= target_end_date),
    CHECK ((status = 'active'  AND archived_at IS NULL)
        OR (status = 'archived' AND archived_at IS NOT NULL))
);
```

### 4.3 任务与阶段

```sql
CREATE TABLE tasks (
    id                TEXT PRIMARY KEY,
    plan_id           TEXT REFERENCES plans(id) ON DELETE CASCADE,
    parent_id         TEXT REFERENCES tasks(id) ON DELETE CASCADE,
    kind              TEXT NOT NULL DEFAULT 'task'
                      CHECK (kind IN ('task', 'stage')),
    title             TEXT NOT NULL CHECK (length(trim(title)) BETWEEN 1 AND 200),
    description       TEXT NOT NULL DEFAULT '',
    status            TEXT CHECK (status IN ('todo', 'in_progress', 'done')),
    priority          INTEGER NOT NULL DEFAULT 0 CHECK (priority BETWEEN 0 AND 3),
    start_date        TEXT CHECK (start_date IS NULL OR length(start_date) = 10),
    due_date          TEXT CHECK (due_date IS NULL OR length(due_date) = 10),
    completed_at      TEXT,
    status_changed_at TEXT NOT NULL,
    sort_order        INTEGER NOT NULL DEFAULT 0,
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL,
    start_time        TEXT CHECK (start_time IS NULL OR (
                          kind = 'task' AND start_date IS NOT NULL
                          AND length(start_time) = 5
                          AND start_time GLOB '[0-2][0-9]:[0-5][0-9]'
                          AND substr(start_time, 1, 2) <= '23')),
    due_time          TEXT CHECK (due_time IS NULL OR (
                          kind = 'task' AND due_date IS NOT NULL
                          AND length(due_time) = 5
                          AND due_time GLOB '[0-2][0-9]:[0-5][0-9]'
                          AND substr(due_time, 1, 2) <= '23'
                          AND (start_time IS NULL OR start_date <> due_date OR start_time <= due_time))),

    -- 日期顺序
    CHECK (start_date IS NULL OR due_date IS NULL OR start_date <= due_date),
    -- 阶段无状态，任务必须有状态
    CHECK ((kind = 'task'  AND status IS NOT NULL)
        OR (kind = 'stage' AND status IS NULL)),
    -- 完成时间与状态一致
    CHECK ((kind = 'stage')
        OR (status = 'done' AND completed_at IS NOT NULL)
        OR (status <> 'done' AND completed_at IS NULL)),
    -- 阶段约束：必须有计划、无父节点、无优先级
    CHECK (kind = 'task'
        OR (plan_id IS NOT NULL AND parent_id IS NULL AND priority = 0))
);
```

> **说明：** SQLite 的 `CHECK` 在结果为 `NULL` 时视为通过，因此额外用「任务必须有状态」的表达式兜底；应用层仍需按 ARCH-03 §10 做完整校验。

**D-TODAY-02 / schema v3 增量：** `m0003_task_times.sql` 为 tasks 增加 `start_time TEXT`、`due_time TEXT`。非空值必须是有效的 `HH:MM`（00–23 时、00–59 分）、普通任务且对应日期非空；同日双方均有时分时开始不得晚于到期。旧数据两列为 NULL，不改原日期/正文，不虚构旧任务的时分。所有任务读模型和字段补丁保留时分，清除日期时同时清除时间；提醒规则继续独立。

### 4.4 依赖

```sql
CREATE TABLE task_dependencies (
    task_id             TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    depends_on_task_id  TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    created_at          TEXT NOT NULL,
    PRIMARY KEY (task_id, depends_on_task_id),
    CHECK (task_id <> depends_on_task_id)
);
```

- 同计划、`kind=task`、无环、非祖先关系由领域服务保证（数据库无法低成本表达）。
- 删除任务自动清理依赖边，不会删除后继任务。

### 4.5 小记

```sql
CREATE TABLE notes (
    id                TEXT PRIMARY KEY,
    content           TEXT NOT NULL CHECK (length(trim(content)) > 0),
    converted_task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
    created_at        TEXT NOT NULL,
    updated_at        TEXT NOT NULL
);

CREATE UNIQUE INDEX ux_notes_converted_task
    ON notes(converted_task_id) WHERE converted_task_id IS NOT NULL;
```

- 一对一约束：一个任务最多被一条小记关联。
- 内容长度上限 20,000 字符由应用层校验（数据库 `length()` 为字符数，可加 CHECK，但为便于后续调整不锁死在 schema）。

### 4.6 日记

```sql
CREATE TABLE journal_entries (
    id         TEXT PRIMARY KEY,
    entry_date TEXT NOT NULL UNIQUE CHECK (length(entry_date) = 10),
    content    TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

- **schema v6：** 去掉 `length(trim(content)) > 0`，允许「正文为空 + 有图片」的日记；无正文且无附件的条目仍由应用层删除，不落库。

### 4.6a 日记图片附件（schema v6 新增）

```sql
CREATE TABLE journal_attachments (
    id             TEXT PRIMARY KEY,
    entry_date     TEXT NOT NULL REFERENCES journal_entries(entry_date) ON DELETE CASCADE,
    position       INTEGER NOT NULL,
    media_type     TEXT NOT NULL CHECK (media_type IN ('image/png', 'image/jpeg')),
    width          INTEGER NOT NULL CHECK (width > 0),
    height         INTEGER NOT NULL CHECK (height > 0),
    byte_size      INTEGER NOT NULL CHECK (byte_size > 0),
    thumbnail_size INTEGER NOT NULL CHECK (thumbnail_size > 0),
    created_at     TEXT NOT NULL
);

CREATE TABLE journal_attachment_data (
    attachment_id TEXT PRIMARY KEY REFERENCES journal_attachments(id) ON DELETE CASCADE,
    bytes         BLOB NOT NULL,
    thumbnail     BLOB NOT NULL
);

CREATE INDEX idx_journal_attachments_date
    ON journal_attachments(entry_date, position);
```

- 附件按 `entry_date` 关联业务主键，删除日记级联删除元数据与原图/缩略图。
- 原图与缩略图分表存放，列表和缩略图条不读取完整原图。
- 单张 ≤ 10MB、单日 ≤ 20 张、像素 ≤ 4,000 万；仅接受 PNG/JPEG（按魔数识别），详见 [DIARY-01](../06-journal/01-overview-and-editor.md) §5.1。

### 4.7 设置

```sql
CREATE TABLE app_settings (
    key        TEXT PRIMARY KEY,
    value      TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

- 值为字符串：布尔 `true/false`，整数十进制，枚举固定字符串，JSON 对象为紧凑 JSON。
- 读取时做类型/范围校验；非法值回退默认值并记 warn 日志，不崩溃。
- 未知键保留在表中（向前兼容），不参与业务。

### 4.8a 定时提醒（schema v2 新增）

规则归属一个任务或小记，业务不变量与时间解释见 [REM-01](../11-reminders/01-reminders-and-notifications.md)；任务阶段不得绑定提醒。提醒不改任务排期；任务日期/时分也不自动创建或修改提醒。

```sql
CREATE TABLE reminders (
    id TEXT PRIMARY KEY,
    task_id TEXT REFERENCES tasks(id) ON DELETE CASCADE,
    note_id TEXT REFERENCES notes(id) ON DELETE CASCADE,
    schedule_kind TEXT NOT NULL CHECK(schedule_kind IN ('once','daily','weekly')),
    local_date TEXT,
    local_time TEXT NOT NULL CHECK(length(local_time)=5),
    weekday INTEGER,
    next_fire_at TEXT,
    last_handled_at TEXT,
    state TEXT NOT NULL CHECK(state IN ('active','paused','finished')),
    revision INTEGER NOT NULL DEFAULT 1 CHECK(revision>=1),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    CHECK ((task_id IS NOT NULL AND note_id IS NULL)
        OR (task_id IS NULL AND note_id IS NOT NULL)),
    CHECK ((schedule_kind='once' AND local_date IS NOT NULL AND weekday IS NULL)
        OR (schedule_kind='daily' AND local_date IS NULL AND weekday IS NULL)
        OR (schedule_kind='weekly' AND local_date IS NULL AND weekday IS NOT NULL
            AND weekday BETWEEN 1 AND 7)),
    CHECK(state='active' OR next_fire_at IS NULL)
);
CREATE UNIQUE INDEX ux_reminders_task ON reminders(task_id) WHERE task_id IS NOT NULL;
CREATE UNIQUE INDEX ux_reminders_note ON reminders(note_id) WHERE note_id IS NOT NULL;
CREATE INDEX idx_reminders_next ON reminders(next_fire_at) WHERE state='active';
CREATE TABLE reminder_deliveries (
    id TEXT PRIMARY KEY,
    reminder_id TEXT NOT NULL REFERENCES reminders(id) ON DELETE CASCADE,
    rule_revision INTEGER NOT NULL CHECK(rule_revision>=1),
    scheduled_for TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK(outcome IN
        ('claimed','submitted','failed','missed','suppressed')),
    handled_at TEXT NOT NULL,
    UNIQUE(reminder_id,rule_revision,scheduled_for)
);
```

- `local_time` 严格解析为 `HH:MM`（24 小时制）；`local_date` 为有效自然日，`weekday` 为 ISO 1–7；服务层禁止阶段、已完成/归档任务上新建激活提醒。
- `active` 且可执行时必须有 `next_fire_at`；更新规则、暂停/恢复、完成/归档引发失效均在单写事务中维护 revision 与游标。平台投递不在事务内等待。
- 调度用 due 索引，账本以 `(reminder_id,rule_revision,scheduled_for)` 去重；不承诺系统级 exactly-once。详情见 REM-01。
- 完整备份包含两表；恢复/导入先暂停调度，重建当前时刻基线后再启用，禁止历史通知重放。

### 4.8 索引

```sql
CREATE INDEX idx_tasks_plan        ON tasks(plan_id);
CREATE INDEX idx_tasks_parent      ON tasks(parent_id);
CREATE INDEX idx_tasks_status      ON tasks(status);
CREATE INDEX idx_tasks_due         ON tasks(due_date)   WHERE status <> 'done';
CREATE INDEX idx_tasks_start       ON tasks(start_date) WHERE status <> 'done';
CREATE INDEX idx_tasks_updated     ON tasks(updated_at);
CREATE INDEX idx_tasks_sort        ON tasks(parent_id, sort_order);
CREATE INDEX idx_dep_prereq        ON task_dependencies(depends_on_task_id);
CREATE INDEX idx_notes_updated     ON notes(updated_at DESC);
CREATE INDEX idx_journal_date      ON journal_entries(entry_date DESC);
```

**查询策略**

- 今日/日历：仅可见相关页面按日期/状态索引取需要的候选，再 `JOIN plans` 过滤 `plans.status='active'`（或 `plan_id IS NULL`）。归类/派生仍遵循 core；完整统计用聚合或有界分批处理，不先把全部未完成任务读入大 Vec 再截断展示（D-RES-01）。
- 计划树：仅打开对应计划详情时按 `plan_id` 查询该计划节点并组装树（单计划通常 <500，设计上限见 §8.2）；不预取所有计划树，离开/隐藏后按 ARCH-01 回收，不长期缓存已访问计划的全树。
- 计划列表进度：`GROUP BY plan_id` 统计叶子任务；在 SQL 或 Rust 中完成，单次查询。
- 小记列表分页：`ORDER BY updated_at DESC LIMIT ? OFFSET ?`；滚动加载。
- 不使用 FTS（第一版无搜索）。

**缓存与查询生命周期（D-RES-01，2026-11-04 已确认）**

- 页面列表查询不读取完整长正文；任务/小记/日记正文只在当前编辑/详情按需读取。未进入模块不建立列表缓存，隐藏或已卸载页面不因事件发起重查。
- 按模块分页/范围在查询层限制结果与峰值分配；完整分组计数、稳定排序、跨时区完成日期与到期边界仍须正确，不能用截断候选实现虚假的低内存。今日仍遵守每组 200→1000 的既有加载规则。
- SQLite 是唯一权威来源；常驻连接和必要调度可保留，页面投影是可回收只读快照。长正文/大型树优先回收；低成本快照只在白名单和最多 120 秒主窗热缓存内保留，路由/ID/分页等轻量会话不等同实体缓存。
- 隐藏期间提交设置/业务变更只更新确认值与相应失效标记；重开查询当前需要范围。旧查询结果不能填回已卸载模型，写回包仍必须由 app 确认处理。
- 资源策略不新增 `app_settings` 键、schema、磁盘业务缓存或独立数据源；两分钟为固定策略上限，不提供新的缓存配置入口。本次仅文档对齐，查询与缓存整改尚待实现/量测。

---

## 5. 迁移

### 5.1 版本规则

- 当前 schema 版本：**6**。`m0001`–`m0004` 保持不变；`m0005_note_files.sql` 增加小记文件树（NOTE-03）；`m0006_journal_attachments.sql` 重建日记表并新增图片附件两表。旧库先预迁移备份再顺序升级。
- v6 在一个 `BEGIN IMMEDIATE` 事务内重建 `journal_entries`（保留 id、日期、正文与时间，仅移除正文非空 CHECK），随后创建附件元数据/二进制两表及索引；重建期间临时停用外键，事务内完成外键与完整性检查，成功或失败都恢复外键开启。旧日记正文与时间不得改写。
- v4 在一个 `BEGIN IMMEDIATE` 事务内重建 tasks 的三态 CHECK，所有旧 `waiting` 转为 `todo`，其余字段逐列保留；任务树、依赖、小记转换关联、提醒/投递账本及既有索引/时分校验触发器完整保留。为防重建时外键级联删除，事务前临时停用外键执行，事务内完成外键和完整性检查，成功或失败都恢复外键开启；失败不留下部分状态/结构/设置变化。
- v4 保留 `tasks.default_sort`、`today.show_unscheduled/show_completed` 原值；将 `today.tomorrow_collapsed` 原值和更新时间复制到 `today.later_collapsed`，缺失时用默认 `true`；删除 `today.show_in_progress/show_waiting/tomorrow_collapsed`。无关设置和历史时间不改写。
- `PRAGMA user_version` 为权威版本；`schema_migrations` 记录历史。
- 迁移脚本只增不改，命名 `m0001_init.sql`、`m0002_xxx.sql`，编译期 `include_str!` 嵌入。
- 每个版本一个事务；DDL 在 SQLite 中可回滚。

### 5.2 启动流程

1. 读取 `user_version`。
2. `= 0` 且库为空 → 顺序执行 m0001–m0006，每版记录 `schema_migrations`，最终 `user_version=6`。
3. `> 当前支持版本` → 拒绝打开，提示「数据由更高版本创建，请升级应用」，不写库。
4. `< 当前版本` → 先将当前数据库创建为唯一槽位 `backups/fastnote-managed.fnsbackup`（`backup_kind=pre_migration`），成功后再逐版本迁移；失败回滚并保留原库与该备份。
5. 迁移后执行 `PRAGMA foreign_key_check` + `quick_check`；异常进入数据恢复流程。
6. 执行迁移的当次启动不创建常规自动备份，避免立即覆盖预迁移回滚点。

### 5.3 兼容承诺

- 同一大版本内，新版本必须能打开旧版本数据库并自动迁移。
- 不做降级迁移；降级需从备份恢复。
- 备份文件内含 schema 版本，恢复时按上述规则处理。

---

## 6. 备份文件格式

- 扩展名 `.fnsbackup`，内容为**完整 SQLite 数据库文件**（不是 ZIP，不加密）。
- 生成方式：`rusqlite::backup::Backup` 在线备份 → 临时文件 → `PRAGMA integrity_check` → 写入元数据 → 原子重命名。
- 备份内 `app_meta` 追加/更新：

| 键 | 内容 |
| --- | --- |
| `backup_created_at` | 备份时间（RFC 3339 UTC） |
| `backup_kind` | `routine` / `pre_migration` / `pre_restore` / `pre_import` / `manual` |
| `backup_app_version` | 生成备份的应用版本 |
| `backup_schema_version` | 生成时的 schema 版本 |
| `backup_data_revision` | 生成时源数据库的 `data_revision` |
| `backup_counts` | 紧凑 JSON：plans/tasks/task_dependencies/note_folders/notes/journals/journal_attachments/reminders/reminder_deliveries 数量；旧 Schema 缺少的集合按 0 读取 |

- 应用管理备份固定为 `<data_dir>/backups/fastnote-managed.fnsbackup`，常规、预迁移、恢复前、导入前四种类型合计只保留这一份；成功的新文件原子替换旧槽位，迁移/恢复/导入当次启动不再创建常规备份。
- 常规自动备份始终开启且无配置键；启动或连续运行跨过本地自然日后，在存在新提交且 DB 工作线程首次安全空闲时执行，同一自然日最多成功一次。外部删除槽位后，下次符合条件的触发需重建。
- 手动备份默认文件名为 `fastnote-backup-YYYYMMDD-HHmmss.fnsbackup`；同秒冲突追加 `-2`，写入 `data.backup_dir` 或平台默认手动备份目录，应用不自动删除。
- 修改 `data.backup_dir` 或恢复默认目录时，先把旧目录中的全部 `.fnsbackup` 复制到目标临时文件并逐一校验；同名追加序号，全部成功后才保存新路径并删除对应源文件。旧目录仅在为空且确认由 FastNote 创建时删除；任一步失败保持原路径和源文件。
- 备份失败不得留下半成品：临时文件命名为 `.tmp`，失败删除。
- 备份**包含**设置表（便于完整恢复），但恢复到其它设备后窗口几何与悬浮球位置会按屏幕范围重新校正。
- 恢复必须先只读检查源文件，在临时数据库完成受支持的旧 Schema 迁移、`foreign_key_check` 与 `integrity_check` 后才原子替换；高于当前支持 Schema 的文件拒绝。成功后自动以 `--restored` 重启，应用管理槽位保留恢复前数据库。

详见 [DATA-02 备份与恢复](../09-data-management/02-backup-and-restore.md)。

---

## 7. 配置项注册表（v1）

> 这是**唯一**的配置键清单。新增键必须同时更新本表与所属模块文档。默认值即首次启动写入值；`app_settings` 中缺失时按默认值处理。

### 7.1 常规与入口

| 键 | 类型 | 默认值 | 取值 | 归属 | 说明 |
| --- | --- | --- | --- | --- | --- |
| `general.entry_mode` | enum | `ball` | `ball` / `tray` | ENTRY | 常驻入口形态；设置修改后立即切换，失败恢复原模式。 |
| `general.autostart` | bool | `false` | — | ENTRY | 系统实际自启状态的持久化快照；读取时校准，变更需平台注册，失败回滚。 |
| `general.close_behavior` | enum | `entry` | `entry` / `quit` | SHELL | 关闭主窗口：最小化到入口 / 退出应用。 |
| `general.first_run_done` | bool | `false` | — | SHELL | 首次启动完成标记（用于决定是否自动显示主窗）。 |

### 7.2 全局快捷键

| 键 | 类型 | 默认值 | 取值 | 归属 | 说明 |
| --- | --- | --- | --- | --- | --- |
| `hotkeys.enabled` | bool | `true` | — | ENTRY | 全局快捷键总开关。 |
| `hotkeys.show_app` | hotkey | `Ctrl+Alt+Space` | 合法组合 | ENTRY | 唤起/聚焦主界面。 |
| `hotkeys.new_task` | hotkey | `Ctrl+Alt+N` | 合法组合 | ENTRY | 打开主界面并聚焦快速添加。 |
| `hotkeys.new_note` | hotkey | `Ctrl+Alt+Q` | 合法组合 | ENTRY | 打开小记快速捕获窗口；合法旧绑定不自动改写。 |
| `hotkeys.new_journal` | hotkey | `Ctrl+Alt+J` | 合法组合 | ENTRY | 唤起主窗并打开触发时本地今日日记编辑器；已有内容继续编辑。 |

- 存储格式：修饰键固定顺序 `Ctrl`→`Alt`→`Shift`→`Super`，其后为主键；必须至少包含 `Ctrl`、`Alt` 或 `Super` 之一，`Shift` 不能作为唯一修饰键。键名使用 `Space`、`A`–`Z`、`0`–`9`、`F1`–`F12`。
- macOS 显示为 `⌃⌥Space` 等；内部仍存同一字符串。
- 空字符串表示单项未设置。`hotkeys.enabled=false` 只注销全局注册并保留四项绑定；重新开启时逐项注册，允许部分成功并记录每项实际状态。
- 全局快捷键仅有表中四项，2026-11-22 用户明确增加新建日记；不新增普通页面导航、主题或其它系统级热键。
- 只扩展现有 `app_settings` 键注册表，不新增表/schema版本。旧库缺失日记键时使用新默认但不补写原行；已有小记 Ctrl+Alt+M、自定义或空绑定不自动覆盖。编辑/确认恢复默认才写最新值，所有四项仍在同一设置事务中校验和提交。

### 7.2a 应用内快捷键

| 键 | 类型 | 默认值 | 取值 | 归属 | 说明 |
| --- | --- | --- | --- | --- | --- |
| `shortcuts.open_today` | shortcut | `Primary+1` | 合法组合/空 | SHELL | 主窗口打开今日任务。 |
| `shortcuts.open_calendar` | shortcut | `Primary+2` | 合法组合/空 | SHELL | 主窗口打开日历。 |
| `shortcuts.open_notes` | shortcut | `Primary+3` | 合法组合/空 | SHELL | 主窗口打开小记。 |
| `shortcuts.open_journal` | shortcut | `Primary+4` | 合法组合/空 | SHELL | 主窗口打开日记。 |
| `shortcuts.open_plans` | shortcut | `Primary+5` | 合法组合/空 | SHELL | 主窗口打开计划板。 |
| `shortcuts.open_settings` | shortcut | `Primary+Comma` | 合法组合/空 | SHELL | 主窗口打开设置。 |
| `shortcuts.new_current` | shortcut | `Primary+N` | 合法组合/空 | SHELL | 执行当前页面的新建主操作。 |
| `shortcuts.save_current` | shortcut | `Primary+S` | 合法组合/空 | SHELL | 保存当前内容；小记快速捕获窗口同样适用。 |
| `shortcuts.close_main_window` | shortcut | `Primary+W` | 合法组合/空 | SHELL | 关闭主窗口并遵循关闭行为设置。 |
| `shortcuts.toggle_edit_preview` | shortcut | `Primary+Slash` | 合法组合/空 | SHELL | 小记/日记切换编辑与预览。 |

- `Primary` 存为平台无关修饰键，Windows/Linux 映射为 `Ctrl`，macOS 映射为 `Command`。存储顺序固定为 `Primary`→`Alt`→`Shift`→主键；主键允许 `A`–`Z`、`0`–`9`、`F1`–`F12`、`Space`、`Comma`、`Slash`。
- 空字符串表示该命令未绑定。`Primary+C/X/V/A/Z/Y`、`Primary+Shift+Z` 等标准文本编辑组合不可绑定；`Tab/Enter/Primary+Enter/Esc/Space/Delete/Backspace/方向键` 等组件交互不属于配置键。
- 十项应用内命令之间不得重复；按当前平台展开 `Primary` 后，也不得与四项全局快捷键重复。缺失键使用默认值，空字符串是有效的「未绑定」；格式非法时尝试该项默认值。启动读到重复或默认值仍冲突时，所有参与该冲突的命令均视为未绑定并记 warn，不按先后顺序覆盖，也不改写数据库或未知设置键。

### 7.3 外观

| 键 | 类型 | 默认值 | 取值 | 归属 | 说明 |
| --- | --- | --- | --- | --- | --- |
| `appearance.theme` | enum | `system` | `system` / `light` / `dark` | SHELL | 既有明暗偏好（core `ThemeMode`），`system` 跟随系统；不改为主题身份。 |
| `appearance.theme_id`（THEME-01 Draft 增补） | enum | `classic_blue` | `mint` / `navy` / `amber` / `coral` / `violet` / `graphite` / `classic_blue` | THEME | 七套内置主题风格（core `ThemeId`）；与明暗独立，只在主题规格确认并实施后接入。 |
| `appearance.density` | enum | `comfortable` | `comfortable` / `compact` | SHELL | 全局信息密度；只调整行高、组件内间距和正文字号。 |
| `appearance.ball_size` | int | `48` | 48–96（px），步长4 | ENTRY | 悬浮球直径；设置页示意预览，松开滑块后保存。 |
| `appearance.ball_opacity` | int | `90` | 30–100（%），步长5 | ENTRY | 悬浮球闲置不透明度；交互立即 100%，闲置满 3s 后用 600ms 缓降至确认值；时长不新增存储键。 |
| `appearance.ball_position` | json | 空 | `{x,y,monitor}` | ENTRY | 上次位置；恢复时按可见屏幕校正。 |
| `appearance.week_starts_on` | enum | `monday` | `monday` / `sunday` | CAL | 日历周起始日。 |

> **主题色占位与扩展（2026-11-22 更新）：** 设置页在 THEME-01 Confirmed 且功能实际接入前，继续显示「后续开放」的不可交互占位。新增键已在本表登记为 Draft 规格，当前不向数据库写入、不复用其它键作临时值。目标为七套独立 Light/Dark 风格，色板与扩展令牌唯一来源为 THEME-01；不持久化 RGB、最终颜色表或 `resolved_mode`，不新增 JSON 配置文件、表或 schema 版本。

### 7.4 任务与今日

| 键 | 类型 | 默认值 | 取值 | 归属 | 说明 |
| --- | --- | --- | --- | --- | --- |
| `tasks.default_sort` | enum | `priority` | `priority` / `due_date` / `created_desc` | TODAY | 仅调整当前关注，始终逾期置顶。 |
| `today.show_unscheduled` | bool | `true` | — | TODAY | 显示「待安排」区域。 |
| `today.show_completed` | bool | `true` | — | TODAY | 显示「今日完成」区域（默认折叠）。 |
| `today.later_collapsed` | bool | `true` | — | TODAY | 稍后默认折叠；设置页可编辑，迁移继承旧明日折叠偏好。 |

当前关注和稍后不提供隐藏开关；旧进行中/等待中开关不映射为隐藏当前关注，避免误隐藏重要任务。`today.later_collapsed` 修改成功后只生成下一次返回/加载今日页的一次性应用意图；今日页内手动展开/折叠是会话状态，不写回设置。

### 7.5 数据与窗口

| 键 | 类型 | 默认值 | 取值 | 归属 | 说明 |
| --- | --- | --- | --- | --- | --- |
| `data.backup_dir` | path | 空 | 绝对路径 | DATA | 空表示使用平台默认手动备份目录；修改或恢复默认时必须先安全迁移现有手动备份，失败保持原值。 |
| `data.manual_backup_notice_ack` | bool | `false` | — | DATA | 当前本地数据配置已确认手动备份为含正文/图片的未加密文件。 |
| `data.full_export_notice_ack` | bool | `false` | — | DATA | 当前本地数据配置已确认完整导出为含正文/图片的未加密文件。 |
| `window.main_geometry` | json | 空 | `{x,y,w,h,maximized}` | SHELL | 逻辑坐标的还原矩形及最大化标记；恢复时校正到可见区域。旧值缺少 `maximized` 时为 `false`。 |

> **已确认（2026-11-02）Q-SHELL-03/04：** 窗口/入口配置存放在本表对应的 SQLite `app_settings`，不另建 `app_meta.json` 副本。最大化不覆盖还原矩形；最小化状态不持久化。设置键不变，无需新增 schema 版本。

**校验与变更**

- 取值范围外或不在步长网格：尺寸/透明度夹取并四舍五入到最近合法步长（等距时取较小值），枚举回退默认，并记录 warn；未知键不处理。
- 主题扩展后：成功读取但缺失/非法 `appearance.theme_id` 时运行时回退 `classic_blue`；既有 `appearance.theme` 仍按原规则回退 `system`，两个值独立。不因回退自动覆盖原行或未知键，不扫描/猜测不存在的旧 RGB 主色设置；用户明确修改/恢复默认才写对应规范键。设置读取本身失败仍返回错误，不以默认主题伪装读取成功。
- 修改设置：单个事务批量写入 → 更新已确认配置快照 → 广播 `SettingsChanged`；可见相关页面即时应用/重查，隐藏/未挂载页面只失效。需要系统调用的项（自启、快捷键、入口模式）单独处理并回滚失败。
- 明暗/风格仅影响颜色，不触发业务重查或为隐藏页/冷驻留构造窗口。沿用现有 DB 工作线程与 UI 事件投影：成功入队后预览、提交后确认，入队失败不预览；按键维护预览/代次，失败只回滚相关键，不覆盖另一键的新意图。具体门禁和颜色同步见 THEME-01 §7.4/§9.3。
- 设置读取本身失败时返回错误，不构造默认快照；只有成功读取表后，缺失或非法的单个已知键才按本注册表默认值降级。设置写请求按键携带单调代次，同键旧回包不得覆盖较新意图；离页不取消已提交写入，结果更新全局确认快照并通过事件/Toast 反馈。
- 悬浮球尺寸与不透明度拖动期间只更新设置页示意图，松开后各提交一次；写入失败恢复已确认值。设置页不提供鼠标穿透或重置球位置，`appearance.ball_position` 仍由拖拽和屏幕越界校正自动维护。
- 全局快捷键先完成格式/重复校验与系统注册，再持久化；任一步失败恢复原绑定。应用内快捷键保存成功后才替换活动映射。全局与应用内分别恢复默认，均需确认并采用全有或全无；具体流程见 SET-03 §2。
- 「恢复默认」按四组独立重置并先确认：外观恢复明暗/密度/球尺寸与闲置不透明度/周起始日；THEME-01 确认并接入后将风格 `appearance.theme_id=classic_blue` 纳入同一事务，不修改通用设置与球位置。任务偏好恢复排序、两个显示开关及稍后默认折叠，只为稍后生成一次性应用意图，不修改分页与其它折叠；全局快捷键与应用内快捷键分别恢复。每组均采用单事务或等价的全有或全无流程，具体见 SET-02/03；主题扩展 Draft/未接入阶段不写新增风格键。

---

## 8. 数据完整性与容量

### 8.1 完整性

- 外键：`plan_id` 级联删除；`parent_id` 级联删除；依赖级联删除；`notes.converted_task_id` 置空。
- 启动时 `quick_check`（≤100MB，通常 < 100ms）；失败则进入 DATA-02 的恢复引导，禁止继续写入。
- 创建备份后对备份文件做完整 `integrity_check`。
- 迁移后执行 `foreign_key_check`，发现孤儿数据中止并回滚。

### 8.2 容量预估与上限

| 数据 | 预期 | 设计上限 | 说明 |
| --- | --- | --- | --- |
| 计划 | 50 | 1,000 | 单计划阶段 ≤ 50，任务 ≤ 2,000 |
| 任务 | 10,000 | 100,000 | 单树深度 ≤ 50（UI 显示限制，数据不限） |
| 依赖边 | 5,000 | 50,000 | 单任务前置 ≤ 20 |
| 小记 | 5,000 | 100,000 | 单条 ≤ 20,000 字符 |
| 日记 | 3,000 | 50,000 | 单篇 ≤ 10,000 字符 |
| 日记图片 | 每篇 0–20 张 | 单张 10MB、单日 20 张 | 原图与缩略图存入数据库；单张像素 ≤ 4,000 万 |
| 数据库 | < 20MB（无图片时） | 500MB | 超过 200MB 时提示备份与清理；含图片时按实际占用提示，删除图片不立即缩小文件 |

- 普通列表每批加载 ≤200 条；今日按既有每组初始 200、每次追加 200、最多 1000 的会话上限。分页须限制查询分配，不意味着把整个数据库先读入内存。
- 长文本编辑超过 20,000 字符时提示性能风险（见各模块）。
- 数据库设计上限不代表单个交换包必须覆盖其全部理论组合；`.fnzip` 导入和导出另受 [DATA-04](../09-data-management/04-zip-dependency-review.md) 的 1 GiB 归档、2 GiB 解压量、1,200,000 条及单项安全门槛约束，超限时不生成不可回读的包。

---

## 9. 验收标准

| 编号 | 验收标准 |
| --- | --- |
| AC-ARCH-16 | 全新启动创建 v6 数据库，`user_version=6`，含三态/时分约束、提醒、小记文件树、日记附件及所有索引。 |
| AC-ARCH-17 | v1–v5 可顺序迁移至 v6；任务状态/时分、正文、日期、关系、提醒、设置和历史时间按对应迁移规则保留，重复启动不重复迁移。 |
| AC-ARCH-18 | 迁移失败时原数据库保持可用，且已生成预迁移备份。 |
| AC-ARCH-19 | 强制结束进程后重启，已提交的事务全部存在，无半个任务树移动。 |
| AC-ARCH-20 | 数据库版本高于应用支持版本时拒绝打开并给出明确提示，不修改文件。 |
| AC-ARCH-21 | 备份文件可在另一平台/设备恢复（schema 兼容时），设置与数据完整。 |
| AC-ARCH-22 | 配置项缺失或非法时应用正常启动并使用默认值。 |
| AC-ARCH-23 | v1–v5 可顺序迁移至 v6；旧日记正文/日期/时间保留，`user_version=6` 且附件两表存在。 |
| AC-ARCH-24 | 删除日记条目级联删除其图片元数据与二进制，不留下孤儿行。 |
| AC-ARCH-33 | 参考机查询 p95：今日在 1 万任务下 <10ms；月历在 1 万任务下 <20ms（含组装）；包含 2,000 任务的计划详情 <30ms。测量口径见 [QA-03 §8](../10-quality/03-test-strategy.md)。 |
| AC-ARCH-34 | 删除计划（归档后）后，其任务、依赖、笔记关联均无残留（外键检查通过）。 |

---

## 10. 待确认问题

> **当前状态：无待确认项。** 
> 如有新增未决问题，请在此登记并注明「当前默认处理」。已关闭的问题归档至 [QA-02](../10-quality/02-risks-and-open-questions.md) §7。
