# THEME-01 桌面应用主题系统设计规范

> 文档编号：THEME-01 ｜ 模块：12 主题系统 ｜ 状态：Confirmed ｜ 更新日期：2026-12-05
> 版本：v1.1 ｜ 范围：7 种主题 × Light / Dark 双模式，v1 仅 Windows x64
> 上游：[ARCH-04 配置注册表](../00-architecture/04-storage-and-data.md)、[ARCH-05 UI 设计系统](../00-architecture/05-ui-design-system.md)、[SET-02 通用与外观](../08-settings/02-general-and-appearance.md)
> 下游：公共组件、五个业务页、设置中心、桌面入口；质量追溯见 [QA-01](../10-quality/01-acceptance-traceability.md) / [QA-02](../10-quality/02-risks-and-open-questions.md)

**用途：** 作为后续主题功能的设计、实现和测试依据。

**状态门禁：** 2026-11-22 用户通过 question 确认了 §16 的设计方向；2026-12-05 用户明确确认本轮 v1.1 全文、16 个色值微调及关联规格已完成最终审阅，THEME-01 转为 Confirmed，Q-THEME-10 关闭。实现已合并到 `main`；同日用户确认十四套 UI、输入/选区/滚动皮肤与键盘/冷热重开手工验收通过。自动测试与用户验收记录见 QA-01 §9。

------------------------------------------------------------------------

## 1. 目标与交付范围

本规范定义一套完整、可扩展的桌面应用主题系统。它不是七组孤立的按钮颜色，而是七套具有统一语义、同时适配浅色和深色模式的设计令牌（Design
Tokens）。

最终提供：

-   7
    种可选主题：清新薄荷、商务深蓝、活力琥珀、醒目珊瑚、灵感紫罗兰、极简石墨、经典亮蓝。
-   每种主题各有 Light 和 Dark 两套独立色板，共 14 套配色。
-   所有主题共用相同的颜色角色和组件映射规则。
-   明暗模式支持跟随系统、强制浅色、强制深色。
-   组件只消费语义令牌，不在组件内部散落硬编码色值。
-   业务状态色（成功、警告、错误）独立于主题主色，确保语义一致。
-   在既有 `ShellPalette`、`ThemeMode`、SQLite 设置仓储和 Windows 主题监听基础上扩展，不新建第二套设置或主题系统。
-   公共控件换肤属于交付范围，包括输入框、文字选区和滚动条；保留 Slint 文本引擎、现有布局和交互契约，不以只同步标准控件明暗代替完整换肤。

### 1.1 设计目标

1.  **风格覆盖广：**
    覆盖清新、专业、温暖、醒目、创意、中性和经典等常见偏好。
2.  **双模式一致：** 切换 Light / Dark 后，主题的色彩性格仍然可辨认。
3.  **层级清晰：** 背景、表面、容器、文字和交互状态有明确区分。
4.  **可读性优先：** 颜色不仅要好看，还要满足文字和控件的对比度要求。
5.  **实现可维护：** 主题和模式是数据配置；组件只使用语义角色。
6.  **向后兼容：** 当前主题色 `rgb(46, 107, 230)` 对应
    `#2E6BE6`，保留为「经典亮蓝」的浅色主色；经典蓝其余颜色采用本文新色板，不要求复刻旧灰阶和旧深色主色。已有明暗偏好保持不变。

### 1.2 非目标

-   不要求每个组件都拥有一套独立颜色。
-   不因切换主题而改变任务状态、业务逻辑或组件布局。
-   不将主题主色用于成功、警告、错误等业务状态。
-   不通过简单反转或统一降低亮度来生成深色主题。
-   不恢复已取消的焦点框、焦点底线或任务选中描边，不增加第二个明暗切换入口或设置保存按钮。
-   不改任务三态、逾期判定、优先级、日期、草稿和保存规则；选中不能覆盖现有任务状态/逾期底色。
-   不改字体、密度、尺寸、圆角、窗口行为和品牌资产；不将 Windows 原生托盘菜单、系统文件对话框、任务栏/托盘/exe 图标强制改为应用主题。
-   不新增网络请求、后台轮询、异步运行时或主题专用数据库，不修改操作系统强调色或 Cargo 依赖缓存。

------------------------------------------------------------------------

## 2. 设计思路与原则

### 2.1 主题风格与明暗模式分离

主题风格回答"界面是什么气质"，明暗模式回答"界面处于哪种亮度环境"。两者必须是两个独立设置：

-   `theme_id`：决定使用哪一种色彩体系。
-   `appearance_mode`：决定使用 Light、Dark，还是跟随系统。
-   `resolved_mode`：运行时实际生效的模式。若
    `appearance_mode = system`，则根据操作系统当前外观解析。

因此，用户可以选择"清新薄荷 + 深色模式"，也可以选择"经典亮蓝 +
浅色模式"。

这三个名称是设计概念，不要求新增三个同名存储字段。项目中 `appearance_mode` 复用已有 core `ThemeMode` 和配置键 `appearance.theme`；新增 `theme_id` 对应 `ThemeId` 和 `appearance.theme_id`。`resolved_mode` 只在运行时计算，已有 `is_dark`/布尔状态可继续复用，禁止同时维护两份明暗枚举和偏好。

### 2.2 使用语义化颜色角色

不要在业务组件中直接写 `#2E6BE6`、`#FFFFFF`
等具体色值。组件应该表达颜色的用途，例如：

-   主操作按钮使用 `primary`。
-   主操作按钮上的文字使用 `onPrimary`。
-   选中导航项使用 `primaryContainer` 和 `onPrimaryContainer`。
-   页面底层使用 `background`。
-   卡片使用 `surface`。
-   卡片或列表项悬停使用 `surfaceHover`。
-   普通文字使用 `text`，辅助说明使用 `textMuted`。
-   链接、文字按钮等非实心背景上的强调文字使用扩展令牌 `primaryText`，不是无条件使用 `primary`。

这样，同一组件不需要知道当前是薄荷主题还是紫罗兰主题。

### 2.3 Light 与 Dark 必须分别设计

深色模式不是浅色模式的反色版本。两种模式需要分别定义：

-   主色明度和饱和度；
-   背景与表面的层级；
-   文字和辅助文字；
-   边框与分割线；
-   选中容器及其前景色。

深色模式避免使用纯黑 `#000000`
作为大面积背景，也避免所有卡片使用同一个深灰色。应使用低亮度、有轻微色相倾向的背景，并通过
`surface`、`surfaceAlt`、`surfaceHover` 建立层次。

### 2.4 主色应当克制使用

主色用于真正需要用户注意的地方：主要操作、当前激活状态、进度、少量强调图标。不要把整个侧边栏、所有卡片或所有图标都涂成主色。

选中区域优先使用浅色或深色的 `primaryContainer`，并搭配
`onPrimaryContainer`，而不是直接使用高饱和度 `primary` 铺满背景。

### 2.5 业务语义色与主题色分离

成功、警告、错误等颜色在所有主题中保持一致。例如，珊瑚主题本身是红色系，但普通激活状态仍使用主题色；错误、逾期风险、危险操作及既有高优先级标记使用独立 `danger` 角色，不因主题相近而混淆。它们不都代表任务执行错误，具体业务含义仍以现有文字/图标和 §6.1 为准。

### 2.6 不依赖颜色表达唯一信息

任务完成、逾期、优先级等状态应同时使用文字、图标或形状表达。颜色是辅助线索，不能成为唯一识别方式。

------------------------------------------------------------------------

## 3. 统一颜色角色定义

以下 16 个角色是所有主题统一的基础颜色接口。Light / Dark 色值见第 4 节。业务语义色见 §5；项目必需的扩展令牌见 §3.2，它们不是另一套平行色板。

  -----------------------------------------------------------------------------------------
  角色                     含义                    使用说明
  ------------------------ ----------------------- ----------------------------------------
  `primary`                主色                    主按钮背景、激活图标、进度填充；强调文字用 `primaryText`

  `onPrimary`              主色前景                放在 `primary` 背景上的文字和图标

  `primaryHover`           主色悬停色              主按钮悬停或按下状态；文字仍使用
                                                   `onPrimary`，需验证对比度

  `primaryContainer`       主色容器                选中导航、普通选中项、强调区域背景；任务行例外见 §6.1

  `onPrimaryContainer`     主色容器前景            放在 `primaryContainer` 上的文字和图标

  `secondary`              辅助色                  次级图标、非文字辅助标记；文字用 `textMuted` 或对应 `onX`

  `secondaryContainer`     辅助容器                普通标签、次级状态背景

  `onSecondaryContainer`   辅助容器前景            放在 `secondaryContainer` 上的文字和图标

  `background`             窗口背景                应用主窗口、页面最底层背景

  `surface`                表面色                  卡片、弹窗、菜单、浮层

  `surfaceAlt`             次级表面                侧边栏、工具栏、次级按钮等；输入主体统一用 `surface`

  `surfaceHover`           表面悬停色              列表项、卡片、菜单项悬停

  `text`                   主要文字                标题、正文、任务名称

  `textMuted`              次要文字                日期、说明、辅助信息

  `border`                 控件边框                输入框、按钮、需要识别的控件边界

  `divider`                分割线                  列表分隔、卡片内部的装饰性分隔
  -----------------------------------------------------------------------------------------

### 3.1 颜色角色使用约束

-   `onX` 表示放在对应背景色上的前景内容，必须与对应背景配对使用。
-   `primaryContainer` 不能与 `textMuted` 随意组合；选中状态文字使用
    `onPrimaryContainer`。
-   `secondaryContainer` 上的文字使用 `onSecondaryContainer`。
-   `divider` 主要用于装饰性分隔，不能代替重要控件的可见边框。
-   `border` 用于输入框、描边按钮等需要被识别的控件边界。
-   正文和辅助文字不要使用低对比度的主题主色代替 `text` / `textMuted`。
-   普通任务标题、日期和优先级文字沿用现有语义映射；不要因选中任务而把整行混合信息替换成 `onPrimaryContainer`。

### 3.2 FastNote 必需的扩展令牌

扩展令牌与基础色板一起由 UI 层集中解析；组件不得各自复制以下常量。仅 `primaryText` 随主题风格变化，其余按明暗模式选择，保留既有中性窗口边缘、透明效果和业务底色。

| 角色 | Light | Dark | 使用约束 |
| --- | --- | --- | --- |
| `primaryText` | 当前主题 `primaryHover` | 当前主题 `primary` | 链接、文字按钮、进行中等强调文字；须在实际底色上达到 4.5:1。不是实心按钮文字。 |
| `windowBorder` | `#C9CFD6` | `#3A414A` | D-SHELL-01 的 1px 中性窗口外沿；最大化隐藏，不随焦点变色。它是装饰性边缘，不代替控件 `border`。 |
| `overlay` | `#0F121659` | `#0000008C` | 模态遮罩，采用 `#RRGGBBAA`；不改遮罩点击/关闭规则。 |
| `shadow` | `#1418201F` | `#00000066` | 保留既有轻量浮层阴影；深色优先表面层级，不新增模糊或重阴影。 |
| `taskTodo` | `#F4F5F7` | `#1D2026` | 未开始任务底色。 |
| `taskProgress` | `#EEF4FF` | `#1B2535` | 进行中任务及当前关注分区既有底色；固定淡蓝属于已确认的业务特例，不是主题色残留。 |
| `taskDone` | `#EDF7F1` | `#1B2B23` | 已完成任务及今日完成分区既有底色。 |
| `taskOverdue` | `#FFF1F0` | `#3A211F` | 既有逾期任务红底，优先于三态；不必与新的 `dangerContainer` 相同。 |

`TaskStyle` 的 hover/pressed 明度派生继续集中维护：浅色 hover `darker(0.01)`、pressed `darker(0.02)`；深色 hover `brighter(0.04)`、pressed `brighter(0.08)`。这些状态在同一业务底色上派生，不替换成普通 `surfaceHover`，不改变真实任务状态。

存量 `ShellPalette.text-tertiary` 应按用途迁移：可用控件的占位/辅助文字使用 `textMuted`；禁用态可在共享组件内统一降低透明度，不继续维护散落的第三套文字色。品牌图片仍使用既有 `brand-icon`/`brand-icon-small`，它们不是需要 `onPrimary` 染色的图标。

------------------------------------------------------------------------

## 4. 七套主题完整色板

每套主题均包含 Light 和 Dark 两套色值。所有色值为不透明 HEX `#RRGGBB`。

七套主题的全部 `primary`/`primaryHover` 保留 v1.0 设计值。v1.1 只对低对比组合涉及的 5 个浅色 `textMuted` 和 11 个 `border` 色值作小幅修正，详见 §8.2；不得因此重新配整套主题。表中的重复「用途」遵循 §3；任务选中、输入聚焦及悬浮球的项目特例以 §6 为准。

### 4.1 清新薄荷 / Fresh Mint

**风格定位：** 自然、清新、轻盈。

  -----------------------------------------------------------------------------------------------------------------------
  颜色角色                                 Light             Dark              用途
  ---------------------------------------- ----------------- ----------------- ------------------------------------------
  `primary`（主色）                        `#087D70`         `#6ED5C2`         主要品牌强调色；主按钮、激活图标、进度条

  `onPrimary`（主色前景）                  `#FFFFFF`         `#073A33`         放在 primary 背景上的文字和图标

  `primaryHover`（主色悬停色）             `#06695F`         `#8AE2D1`         主按钮悬停/按下反馈

  `primaryContainer`（主色容器）           `#DDF3EC`         `#16483F`         选中导航、普通选中项、强调区域；任务行见 §6.1

  `onPrimaryContainer`（主色容器前景）     `#07584F`         `#B7F1E3`         放在 primaryContainer 上的文字和图标

  `secondary`（辅助色）                    `#4C756B`         `#A8C8BC`         次级图标、非文字辅助标记

  `secondaryContainer`（辅助容器）         `#E3EFEA`         `#293F38`         普通标签、次级状态背景

  `onSecondaryContainer`（辅助容器前景）   `#304D45`         `#D3E9DF`         放在 secondaryContainer 上的文字

  `background`（窗口背景）                 `#F4FAF8`         `#101B19`         应用主窗口、页面最底层背景

  `surface`（表面色）                      `#FFFFFF`         `#172521`         卡片、弹窗、菜单、浮层

  `surfaceAlt`（次级表面）                 `#EAF5F1`         `#20332D`         侧边栏、工具栏、次级按钮等区域

  `surfaceHover`（表面悬停色）             `#E0F0E9`         `#294039`         列表项、卡片、菜单项悬停

  `text`（主要文字）                       `#1F3933`         `#E6F2ED`         标题、正文、任务名称

  `textMuted`（次要文字）                  `#546F66`         `#B0C5BB`         日期、说明、辅助信息

  `border`（控件边框）                     `#738B81`         `#6E8E83`         输入框、按钮、需要识别的控件边界

  `divider`（分割线）                      `#D6E7E0`         `#344B42`         列表分隔、卡片内部的装饰性分隔
  -----------------------------------------------------------------------------------------------------------------------

### 4.2 商务深蓝 / Professional Navy

**风格定位：** 专业、沉稳、理性。

  -----------------------------------------------------------------------------------------------------------------------
  颜色角色                                 Light             Dark              用途
  ---------------------------------------- ----------------- ----------------- ------------------------------------------
  `primary`（主色）                        `#355C8C`         `#A4C7F3`         主要品牌强调色；主按钮、激活图标、进度条

  `onPrimary`（主色前景）                  `#FFFFFF`         `#173451`         放在 primary 背景上的文字和图标

  `primaryHover`（主色悬停色）             `#294A73`         `#BCD7F8`         主按钮悬停/按下反馈

  `primaryContainer`（主色容器）           `#E0EBF8`         `#263F5B`         选中导航、普通选中项、强调区域；任务行见 §6.1

  `onPrimaryContainer`（主色容器前景）     `#233F61`         `#D6E7FF`         放在 primaryContainer 上的文字和图标

  `secondary`（辅助色）                    `#566C84`         `#B4C4D8`         次级图标、非文字辅助标记

  `secondaryContainer`（辅助容器）         `#E6ECF3`         `#303F52`         普通标签、次级状态背景

  `onSecondaryContainer`（辅助容器前景）   `#34475D`         `#DEE7F2`         放在 secondaryContainer 上的文字

  `background`（窗口背景）                 `#F4F7FB`         `#111923`         应用主窗口、页面最底层背景

  `surface`（表面色）                      `#FFFFFF`         `#1A2634`         卡片、弹窗、菜单、浮层

  `surfaceAlt`（次级表面）                 `#EAF0F7`         `#243346`         侧边栏、工具栏、次级按钮等区域

  `surfaceHover`（表面悬停色）             `#E1EAF4`         `#2D4055`         列表项、卡片、菜单项悬停

  `text`（主要文字）                       `#24364B`         `#E8EEF7`         标题、正文、任务名称

  `textMuted`（次要文字）                  `#55697F`         `#B5C2D2`         日期、说明、辅助信息

  `border`（控件边框）                     `#71859D`         `#768EA8`         输入框、按钮、需要识别的控件边界

  `divider`（分割线）                      `#D8E2EE`         `#35475C`         列表分隔、卡片内部的装饰性分隔
  -----------------------------------------------------------------------------------------------------------------------

### 4.3 活力琥珀 / Warm Amber

**风格定位：** 温暖、活力、积极。

  -----------------------------------------------------------------------------------------------------------------------
  颜色角色                                 Light             Dark              用途
  ---------------------------------------- ----------------- ----------------- ------------------------------------------
  `primary`（主色）                        `#9C5413`         `#F3B96F`         主要品牌强调色；主按钮、激活图标、进度条

  `onPrimary`（主色前景）                  `#FFFFFF`         `#48270A`         放在 primary 背景上的文字和图标

  `primaryHover`（主色悬停色）             `#82420D`         `#FFCC8D`         主按钮悬停/按下反馈

  `primaryContainer`（主色容器）           `#FBE8CD`         `#573719`         选中导航、普通选中项、强调区域；任务行见 §6.1

  `onPrimaryContainer`（主色容器前景）     `#6A390C`         `#FFE0B7`         放在 primaryContainer 上的文字和图标

  `secondary`（辅助色）                    `#80613A`         `#D8BC91`         次级图标、非文字辅助标记

  `secondaryContainer`（辅助容器）         `#F3E8D7`         `#483721`         普通标签、次级状态背景

  `onSecondaryContainer`（辅助容器前景）   `#5D452A`         `#F0DDBF`         放在 secondaryContainer 上的文字

  `background`（窗口背景）                 `#FFFAF3`         `#1D1711`         应用主窗口、页面最底层背景

  `surface`（表面色）                      `#FFFFFF`         `#292016`         卡片、弹窗、菜单、浮层

  `surfaceAlt`（次级表面）                 `#FFF0DD`         `#382B1D`         侧边栏、工具栏、次级按钮等区域

  `surfaceHover`（表面悬停色）             `#FCE9D1`         `#453522`         列表项、卡片、菜单项悬停

  `text`（主要文字）                       `#4C3926`         `#F6EBDD`         标题、正文、任务名称

  `textMuted`（次要文字）                  `#755D43`         `#D1BDA3`         日期、说明、辅助信息

  `border`（控件边框）                     `#98764F`         `#9B7F58`         输入框、按钮、需要识别的控件边界

  `divider`（分割线）                      `#EBDCC8`         `#4B3A27`         列表分隔、卡片内部的装饰性分隔
  -----------------------------------------------------------------------------------------------------------------------

### 4.4 醒目珊瑚 / Vivid Coral

**风格定位：** 鲜明、热情、有表现力。

  -----------------------------------------------------------------------------------------------------------------------
  颜色角色                                 Light             Dark              用途
  ---------------------------------------- ----------------- ----------------- ------------------------------------------
  `primary`（主色）                        `#B92E3D`         `#FF9AA0`         主要品牌强调色；主按钮、激活图标、进度条

  `onPrimary`（主色前景）                  `#FFFFFF`         `#5A1720`         放在 primary 背景上的文字和图标

  `primaryHover`（主色悬停色）             `#A12534`         `#FFB3B6`         主按钮悬停/按下反馈

  `primaryContainer`（主色容器）           `#FBE4E6`         `#5B252D`         选中导航、普通选中项、强调区域；任务行见 §6.1

  `onPrimaryContainer`（主色容器前景）     `#7D1F2B`         `#FFD9DC`         放在 primaryContainer 上的文字和图标

  `secondary`（辅助色）                    `#96565D`         `#DDB2B7`         次级图标、非文字辅助标记

  `secondaryContainer`（辅助容器）         `#F7E7E9`         `#4B3035`         普通标签、次级状态背景

  `onSecondaryContainer`（辅助容器前景）   `#64363D`         `#F2D9DC`         放在 secondaryContainer 上的文字

  `background`（窗口背景）                 `#FFF7F7`         `#1F1417`         应用主窗口、页面最底层背景

  `surface`（表面色）                      `#FFFFFF`         `#2B1D21`         卡片、弹窗、菜单、浮层

  `surfaceAlt`（次级表面）                 `#FCEBED`         `#3A252B`         侧边栏、工具栏、次级按钮等区域

  `surfaceHover`（表面悬停色）             `#F8E1E4`         `#482D34`         列表项、卡片、菜单项悬停

  `text`（主要文字）                       `#4D2C30`         `#F7E9EB`         标题、正文、任务名称

  `textMuted`（次要文字）                  `#7A555B`         `#D4B8BD`         日期、说明、辅助信息

  `border`（控件边框）                     `#A36D75`         `#A9717B`         输入框、按钮、需要识别的控件边界

  `divider`（分割线）                      `#EED8DC`         `#533840`         列表分隔、卡片内部的装饰性分隔
  -----------------------------------------------------------------------------------------------------------------------

### 4.5 灵感紫罗兰 / Creative Violet

**风格定位：** 创意、优雅、科技。

  -----------------------------------------------------------------------------------------------------------------------
  颜色角色                                 Light             Dark              用途
  ---------------------------------------- ----------------- ----------------- ------------------------------------------
  `primary`（主色）                        `#6946AD`         `#C3A8FF`         主要品牌强调色；主按钮、激活图标、进度条

  `onPrimary`（主色前景）                  `#FFFFFF`         `#35205F`         放在 primary 背景上的文字和图标

  `primaryHover`（主色悬停色）             `#583895`         `#D5C1FF`         主按钮悬停/按下反馈

  `primaryContainer`（主色容器）           `#EEE6FC`         `#3C2B5E`         选中导航、普通选中项、强调区域；任务行见 §6.1

  `onPrimaryContainer`（主色容器前景）     `#482C83`         `#E9DBFF`         放在 primaryContainer 上的文字和图标

  `secondary`（辅助色）                    `#705F89`         `#C8B9E0`         次级图标、非文字辅助标记

  `secondaryContainer`（辅助容器）         `#EFEAF5`         `#40364F`         普通标签、次级状态背景

  `onSecondaryContainer`（辅助容器前景）   `#514368`         `#E7DDF6`         放在 secondaryContainer 上的文字

  `background`（窗口背景）                 `#F9F7FD`         `#191521`         应用主窗口、页面最底层背景

  `surface`（表面色）                      `#FFFFFF`         `#241E30`         卡片、弹窗、菜单、浮层

  `surfaceAlt`（次级表面）                 `#F0EBF9`         `#302840`         侧边栏、工具栏、次级按钮等区域

  `surfaceHover`（表面悬停色）             `#EAE3F6`         `#3A304B`         列表项、卡片、菜单项悬停

  `text`（主要文字）                       `#3A3150`         `#F0EAF9`         标题、正文、任务名称

  `textMuted`（次要文字）                  `#6C607C`         `#C6B9D9`         日期、说明、辅助信息

  `border`（控件边框）                     `#8D7AA8`         `#89799D`         输入框、按钮、需要识别的控件边界

  `divider`（分割线）                      `#E4DDF0`         `#4B405E`         列表分隔、卡片内部的装饰性分隔
  -----------------------------------------------------------------------------------------------------------------------

### 4.6 极简石墨 / Minimal Graphite

**风格定位：** 克制、中性、简洁。

  -----------------------------------------------------------------------------------------------------------------------
  颜色角色                                 Light             Dark              用途
  ---------------------------------------- ----------------- ----------------- ------------------------------------------
  `primary`（主色）                        `#48566A`         `#BCC8D8`         主要品牌强调色；主按钮、激活图标、进度条

  `onPrimary`（主色前景）                  `#FFFFFF`         `#273342`         放在 primary 背景上的文字和图标

  `primaryHover`（主色悬停色）             `#364253`         `#D4DDE8`         主按钮悬停/按下反馈

  `primaryContainer`（主色容器）           `#E6EBF1`         `#303C4B`         选中导航、普通选中项、强调区域；任务行见 §6.1

  `onPrimaryContainer`（主色容器前景）     `#2C3746`         `#E2E9F2`         放在 primaryContainer 上的文字和图标

  `secondary`（辅助色）                    `#586575`         `#BAC5D2`         次级图标、非文字辅助标记

  `secondaryContainer`（辅助容器）         `#E9EDF1`         `#37424F`         普通标签、次级状态背景

  `onSecondaryContainer`（辅助容器前景）   `#394553`         `#E0E6EE`         放在 secondaryContainer 上的文字

  `background`（窗口背景）                 `#F6F7F9`         `#15191F`         应用主窗口、页面最底层背景

  `surface`（表面色）                      `#FFFFFF`         `#20262F`         卡片、弹窗、菜单、浮层

  `surfaceAlt`（次级表面）                 `#EBEEF2`         `#2B333E`         侧边栏、工具栏、次级按钮等区域

  `surfaceHover`（表面悬停色）             `#E2E6EC`         `#35404D`         列表项、卡片、菜单项悬停

  `text`（主要文字）                       `#2C3542`         `#EDF0F5`         标题、正文、任务名称

  `textMuted`（次要文字）                  `#5A6675`         `#B9C1CC`         日期、说明、辅助信息

  `border`（控件边框）                     `#768291`         `#7F8D9E`         输入框、按钮、需要识别的控件边界

  `divider`（分割线）                      `#DCE1E8`         `#424D5B`         列表分隔、卡片内部的装饰性分隔
  -----------------------------------------------------------------------------------------------------------------------

### 4.7 经典亮蓝 / Classic Blue

**风格定位：** 现代、清晰、高效；保留现有品牌色。

  -----------------------------------------------------------------------------------------------------------------------
  颜色角色                                 Light             Dark              用途
  ---------------------------------------- ----------------- ----------------- ------------------------------------------
  `primary`（主色）                        `#2E6BE6`         `#8FB3FF`         主要品牌强调色；主按钮、激活图标、进度条

  `onPrimary`（主色前景）                  `#FFFFFF`         `#102C5F`         放在 primary 背景上的文字和图标

  `primaryHover`（主色悬停色）             `#245ACB`         `#A9C4FF`         主按钮悬停/按下反馈

  `primaryContainer`（主色容器）           `#E5EEFF`         `#243F70`         选中导航、普通选中项、强调区域；任务行见 §6.1

  `onPrimaryContainer`（主色容器前景）     `#173E89`         `#DCE8FF`         放在 primaryContainer 上的文字和图标

  `secondary`（辅助色）                    `#526B91`         `#B5C8E8`         次级图标、非文字辅助标记

  `secondaryContainer`（辅助容器）         `#E9EFF8`         `#2E3F59`         普通标签、次级状态背景

  `onSecondaryContainer`（辅助容器前景）   `#344C70`         `#DCE7F8`         放在 secondaryContainer 上的文字

  `background`（窗口背景）                 `#F5F8FF`         `#111A2A`         应用主窗口、页面最底层背景

  `surface`（表面色）                      `#FFFFFF`         `#1A2740`         卡片、弹窗、菜单、浮层

  `surfaceAlt`（次级表面）                 `#EAF1FF`         `#243654`         侧边栏、工具栏、次级按钮等区域

  `surfaceHover`（表面悬停色）             `#E0EAFE`         `#2D4265`         列表项、卡片、菜单项悬停

  `text`（主要文字）                       `#1F3152`         `#E8EFFC`         标题、正文、任务名称

  `textMuted`（次要文字）                  `#546989`         `#B6C6E4`         日期、说明、辅助信息

  `border`（控件边框）                     `#6E84AC`         `#7490BC`         输入框、按钮、需要识别的控件边界

  `divider`（分割线）                      `#D7E2F5`         `#344968`         列表分隔、卡片内部的装饰性分隔
  -----------------------------------------------------------------------------------------------------------------------

**兼容说明：** Light 模式的 `primary` 固定为现有品牌色 `#2E6BE6`（RGB
46, 107, 230），不得在迁移时擅自替换。

**D-THEME-05（2026-11-22 用户确认）：** 采用本文新的经典亮蓝色板。旧实现的深色主色 `#6E9BFF` 更新为 `#8FB3FF`，浅色底色 `#F6F7F9` 更新为 `#F5F8FF`；其余新角色及全局业务前景色也按本文接入。兼容指浅色品牌主色、已有明暗偏好和功能行为，不代表所有旧像素颜色不变。固定业务底色、窗口边缘和品牌资产按 §3.2 / §6 的例外保留。

------------------------------------------------------------------------

## 5. 全局业务语义色

成功、警告、错误在 Light / Dark 之间切换，但不受 `theme_id` 影响。`SemanticPalette` 集中定义以下九个角色，补齐实心语义按钮的独立前景，不能继续借用主题相关的 `onPrimary`。

| 角色 | Light | Dark | 用途 |
| --- | --- | --- | --- |
| `success` | `#176B3A` | `#81D6A0` | 完成/成功图标、文字，成功实心背景。 |
| `onSuccess` | `#FFFFFF` | `#101215` | 实心成功背景上的勾选图标/文字。 |
| `successContainer` | `#E6F4EA` | `#193D2A` | 成功标签/消息背景，前景使用 `success`。 |
| `warning` | `#8A4B08` | `#F2C46D` | 警告、前置未完成、既有归属信息及中优先级图标。 |
| `onWarning` | `#FFFFFF` | `#101215` | 实心警告背景上的文字/图标，不用于软容器。 |
| `warningContainer` | `#FFF1D6` | `#4B3518` | 警告标签/消息背景，前景使用 `warning`。 |
| `danger` | `#B3261E` | `#FFB4AB` | 错误、逾期、删除及高优先级图标；危险实心背景。 |
| `onDanger` | `#FFFFFF` | `#101215` | 实心危险按钮及标题栏关闭激活态上的文字/图标。 |
| `dangerContainer` | `#FCE8E7` | `#5B2525` | 错误标签/消息及关闭 hover 背景，前景使用 `danger`；任务逾期底色另用 `taskOverdue`。 |

普通信息 `info` 是明确的主题相关例外：强调信息容器用 `primaryContainer` 背景 + `onPrimaryContainer` **文字**，图标可用 `primary`；无容器的说明用 `textMuted`，需要可操作强调时用 `primaryText`。不要将 `primary` 直接当作容器内文字，否则薄荷/经典蓝浅色无法满足 4.5:1；计划健康 info 继续沿用 `textMuted`，不新建业务状态。

语义实心按钮状态由共享样式统一派生：浅色 hover `darker(0.10)`、pressed `darker(0.25)`；深色 hover `brighter(0.04)`、pressed `brighter(0.08)`，前景始终使用各自 `onSuccess/onWarning/onDanger`。必须使用 Slint 实际颜色运算复核，不把主题 `primaryHover` 用于危险按钮。

### 5.1 状态色使用规则

-   成功状态不能只依赖绿色：同时提供勾选图标或"已完成"文字。
-   警告状态不能只依赖黄色：同时提供警告图标或明确文案。
-   错误状态使用 `danger`，危险操作按钮可使用错误前景/背景组合。
-   删除确认弹窗的标题/说明保持 `text`/`textMuted`，危险图标和按钮使用 `danger`；实心危险按钮文字用 `onDanger`，取消按钮仍用常规次级样式，不把整段说明都染红。
-   普通选中状态使用主题色，不要误用 `success` 或 `danger`。
-   `warning` 在已有计划/阶段归属信息中是已确认的信息分类色，不表示归属本身有错误；不要为了新主题删除这类提示或新增业务告警。
-   高/中优先级图标分别使用 `danger`/`warning`，低优先级图标及优先级文字沿用中性 `textMuted`，保留文字/tooltip，不把当前主题主色等同高优先级。

------------------------------------------------------------------------

## 6. 组件颜色映射规范

所有应用自绘组件必须使用统一映射。此次只调整颜色和等效控件皮肤，不改变既有布局、圆角、尺寸、阴影层级或业务交互；任务、关闭操作和桌面入口的特例优先于普通组件规则。

| 组件 / 场景 | 背景 | 前景 / 图标 | 边界 / 状态 |
| --- | --- | --- | --- |
| 应用窗口 / 主内容区 | `background` | `text` | 窗口外沿另用中性 `windowBorder`，最大化隐藏。 |
| 侧边栏 / 顶部工具栏 | `surfaceAlt` | `text` / `textMuted` | 装饰分隔用 `divider`；导航当前项用主题容器。 |
| 普通卡片 | `surface` | `text` / `textMuted` | 装饰分隔用 `divider`，必须识别的边界用 `border`。 |
| 普通卡片 / 菜单项 hover | `surfaceHover` | `text` / `textMuted` | 辅助文字仍须可读；任务行按 §6.1 派生。 |
| 主按钮 | `primary` | `onPrimary` | 无额外焦点描边。 |
| 主按钮 hover / pressed | `primaryHover` | `onPrimary` | 保留共享按下反馈，不改变布局或添加持续动画。 |
| 次级按钮 | `surfaceAlt` | `text` | `border`；不把已有 Ghost 工具栏重新加框。 |
| 描边按钮 | `surface` | `primaryText` | `border`。 |
| 文字按钮 / 链接 | 透明或 `surfaceHover` | `primaryText` | 无常驻边框；不是默认将所有工具栏文字染成主色。 |
| 既有 Ghost 工具栏 | 透明，hover/pressed 用轻表面 | `text` / `textMuted` | 保留 D-UI-01 的图标＋文字、无常驻框线。 |
| 选中导航 / 普通列表项 | `primaryContainer` | `onPrimaryContainer` | 保留已有当前项标记/勾选等非颜色表达。 |
| 选中任务 | 三态或逾期底色 | 标题 `text`，信息按业务语义 | 选中不覆盖状态/风险底色，不恢复选中描边。 |
| 普通 / 激活图标 | 透明 | `textMuted` / `primary` | 标签、按钮文字须独立满足文字要求。 |
| 输入框 / 占位文字 | `surface` | `text` / `textMuted` | 默认及聚焦均保持 `border`，不加焦点框或蓝色底线。 |
| 输入框文字选区 | `primaryContainer` | `onPrimaryContainer` | 保留真实选区、光标和文本引擎；不是焦点装饰。 |
| 输入框错误态 | `surface` | `text` | `danger` 边框＋可读错误文案，不能被去焦点框的覆盖层隐藏。 |
| 普通表单复选框未选中 / 已选中 | `surface` / `primary` | `textMuted` / `onPrimary` | `border` / `primary`；任务完成勾选另用 `success`＋`onSuccess`。 |
| 单选框 | `surface` | `primary` | `border` / `primary`。 |
| 开关开启 / 关闭 | `primaryContainer` / `surfaceAlt` | 统一滑块 `primary` / `textMuted` | 保留滑块位置等非颜色状态表达；边界按实际可识别性核验。 |
| 计划 / 阶段进度填充 | 未满 `primary`，100% `success` | 计数按既有业务语义 | 无任务继续显示「暂无任务」，不伪造 0%。 |
| 进度轨道 | `surfaceAlt` | — | 保留既有轨道层级；填充与实际轨道对比度须核验。 |
| 普通 / 强调标签 | `secondaryContainer` / `primaryContainer` | `onSecondaryContainer` / `onPrimaryContainer` | 不把业务状态标签当普通主题标签。 |
| 成功 / 警告 / 错误标签 | 各自 `XContainer` | 各自 `success` / `warning` / `danger` | 保留文字/图标，主题风格切换不改语义色。 |
| 危险实心按钮 | `danger` | `onDanger` | hover/pressed 按 §5 派生，取消仍是次级按钮。 |
| 普通关闭 / 清除操作 | 默认透明/常规表面，hover 用 `dangerContainer` | 默认中性，hover/pressed 用危险色 | 保留既有关闭/删除区别；标题栏实心激活态用 `danger`＋`onDanger`。 |
| Dialog / Popover / Tooltip | `surface` 或既有次级表面 | `text` / `textMuted` | `border` 或共享 `shadow`；模态遮罩用 `overlay`。 |
| 日期选择器 | `surface` | `text` | 选中日期用 `primaryContainer`＋`onPrimaryContainer`；不改组合草稿/应用/取消行为。 |
| 今天日期 / 标记 | `surface` 或既有实心标记 | 文字 `primaryText`；实心标记 `onPrimary` | 非文字标记/日期选中边框可用 `primary`，不得据此恢复输入焦点框。 |
| 滚动条轨道 / 滑块 | 透明或 `surfaceAlt` / `border` | — | 滑块 hover 可用 `secondary`；同时核验外侧与轨道背景。 |
| 实际键盘焦点 | 不改变主体 | 不改变文字 | `ShellFocus.show-indicators` 继续关闭，Tab/Enter/Space/Esc 和恢复机制保留。 |
| 拖拽目标 | `primaryContainer` | `onPrimaryContainer` | `primary` 虚线/标记仅用于已有拖拽反馈，不新增拖拽功能。 |
| 空状态图标 | 透明或 `surfaceAlt` | `secondary` / `textMuted` | 保留既有单色线性图标，不新建插画资产。 |
| 悬浮球圆形底色 | `primary`（现有 `accent`） | 既有彩色/反色品牌图片 | 2026-11-22 后续用户确认改为当前主色；保留结构、边缘及交互，不改 Logo 内部底板/图片；闲置缓降见 SET-02 §3.3。 |

Windows 原生托盘菜单、系统文件对话框及系统绘制的窗口回退框架不受上述应用自绘映射控制；只维持平台已支持的明暗匹配，不重写为自绘菜单或修改系统颜色。品牌资产、固定业务底色和上述原生区域必须在颜色扫描的例外清单中注明理由。

### 6.1 任务与计划场景的补充规则

-   **D-THEME-04：保留既有业务特例。** 共享 `TaskStyle` 使用 §3.2 的三态底色，core 已派生的逾期标记优先使用 `taskOverdue`；选中不替换底色或整行文字，也不恢复描边。顺序为「逾期风险 → 真实任务三态 → 同底色 hover/pressed」，已完成不因旧到期时间而变红。
-   标题保持 `text`，已完成标题仍满足 7:1 并保留删除线；辅助信息可使用 `textMuted`，不使用禁用透明度使可阅读任务变灰不可读。普通日期使用 `textMuted`，已有逾期提示使用 `danger`＋「已逾期」，不改变日期是否可选和保存校验。
-   未开始状态文字中性，进行中状态文字使用 `primaryText`，完成状态及完成计数使用 `success`；任务完成圆形勾选为 `success` 填充＋`onSuccess` 勾，不能套普通表单复选框的主题主色规则。
-   已有计划/阶段/父任务归属和前置未完成信息继续使用 `warning` 并保留名称、数量或说明；高/中优先级图标分别 `danger`/`warning`，低优先级及优先级文字保持中性。任务信息分段着色，不把整段混合摘要染成同一颜色。
-   计划/阶段进度未满用 `primary`、100% 用 `success`；完成数、叶子进度和祖先状态仍服从 core，不为主题新增计算规则。
-   已存在的即将到期/日期冲突提示可使用 `warning`，操作失败使用 `danger`；不为配色新增「即将到期」判定阈值、告警状态、查询或调度功能。
-   今日任务、计划板、日历共用映射；保留四区结构、日期分组、日历预览数量、归档只读和草稿保护。小记/日记中的已有任务摘要复用相同投影。

### 6.2 组件交互状态

  ----------------------------------------------------------------------------------------------
  状态                                建议规则
  ----------------------------------- ----------------------------------------------------------
  Default                             使用组件默认颜色映射

  Hover                               普通表面用 `surfaceHover`，主按钮用 `primaryHover`；任务/语义按钮按专用规则

  Pressed                             主按钮用 `primaryHover`，语义按钮见 §5，任务按 §3.2 同底色派生；保留既有按下反馈

  Focused                             保留实际聚焦，边框不因焦点变主色，不画焦点环/底线（D-TODAY-07）

  Selected                            普通项使用主题容器配对；任务行保留状态/风险底色

  Disabled                            降低整体强调度；文字使用 `textMuted`
                                      并适当降低不透明度，背景使用 `surfaceAlt`，边界使用
                                      `divider`

  Loading                             保持原语义色，复用静态骨架/进度文案，不新增持续旋转或闪烁动画

  Error                               使用独立 `danger` 语义色

  Success                             使用独立 `success` 语义色
  ----------------------------------------------------------------------------------------------

禁用状态建议同时降低不透明度和交互能力，但要避免把文字透明度降得过低。禁用控件不应响应点击，也不应仅靠颜色表示禁用。

沿用现有共享禁用透明度 45%，不要对父控件与文字重复叠加降透明度。真正不可交互的 Disabled 状态不按普通可用文字的 WCAG 最低对比度验收，但仍需可辨认并在无障碍状态中表达禁用；只读且仍需阅读的内容不属于这一豁免。Pressed 反馈只复用既有轻量状态，不改变布局。

------------------------------------------------------------------------

## 7. Light / Dark 模式细节

### 7.1 Light 模式

-   `background` 是整个工作区的底色。
-   `surface` 通常为白色，承载卡片、弹窗、菜单。
-   `surfaceAlt` 用于侧边栏、工具栏等次级区域。
-   `surfaceHover` 应能被察觉，但不能强到像选中状态。
-   主要文字使用 `text`，说明文字使用 `textMuted`。
-   分割线尽量轻，重要输入框和按钮边界使用 `border`。

### 7.2 Dark 模式

-   不使用纯黑作为整个窗口背景。
-   `background` 应比 `surface` 更暗，`surfaceAlt` 和 `surfaceHover`
    逐级抬高亮度。
-   主色通常比 Light 模式更亮，以便在深色背景中保持可见。
-   深色模式主按钮可以使用浅色主色，并搭配深色 `onPrimary`。
-   正文使用柔和的浅色，而不是纯白铺满所有区域。
-   不要给每张卡片都加明显阴影；深色模式优先通过表面亮度和边界建立层次。
-   避免大面积高饱和主色背景，以免造成视觉疲劳。

### 7.3 系统模式切换

-   `system` 模式应监听操作系统外观变化。
-   仅当用户选择 `system` 时，系统外观变化才自动更新应用。
-   用户明确选择 `light` 或 `dark` 后，不应被系统变化覆盖。
-   切换模式应即时更新所有组件，不需要重启应用。
-   切换主题时保留当前明暗模式；切换明暗模式时保留当前主题。
-   沿用现有 Windows `AppsUseLightTheme` 读取和 `WM_SETTINGCHANGE` 隐藏通知窗口，不新增线程、定时轮询或 `dark-light` 依赖。读取失败回退当前主题的浅色，不能顺带改变主题风格。
-   监听失败沿用窗口主题事件、重新显示/获得焦点时核验的降级路径，记录不含用户内容的诊断，不宣称始终能实时获知系统变化。

### 7.4 多窗口与按需加载

-   主题选择、明暗偏好及待确认预览由 app 层单一状态管理；Slint 全局是组件实例内的全局，不是跨全部窗口自动共享的进程单例。
-   在一次 UI 更新中同步所有已存在的主窗、悬浮球、自绘入口菜单及其它应用自绘顶层窗口。标准 `Palette.color-scheme` 也同步，但它不负责七套完整颜色映射，见 §9.4。
-   无主窗的冷驻留只更新轻量主题状态和已存在入口，禁止为了换主题创建主窗、业务模型、图片查看器或预查询隐藏页。
-   隐藏/未挂载页面不重查业务；重新创建/显示窗口前应用最新主题，让第一帧正确。主题变化不延长 120 秒热缓存，不改变回收/草稿保护策略。
-   不重建页面来强制换色，不丢失路由、滚动位置、选中日期、文本选区或未保存草稿；跨线程回包经既有通道与 UI 事件循环投影，不从 DB 线程直接操作 Slint。

------------------------------------------------------------------------

## 8. 可访问性与对比度要求

采用 WCAG 2.2 的文本/非文本对比度原则，并保留 FastNote ARCH-05 的更高正文要求：

-   标题、正文、任务标题与实际背景：至少 `7:1`。
-   辅助说明、日期、占位、链接、按钮及标签等普通字号文字：至少 `4.5:1`，不能因使用主题强调色降低要求。
-   WCAG 对大字号文字允许 `3:1`；本功能不扩大字号，也不以此降低现有正文标准。
-   重要控件边界、勾选/激活图标、进度填充等非文字识别元素：至少 `3:1`，按实际相邻背景检查，不只检查白色输入框内部。
-   装饰性分割线不承担控件识别功能，可以低于控件边界的对比度要求。
-   不要只通过颜色传达状态，必须辅以文字、图标或形状。

**焦点例外：** 用户确认继续执行 D-TODAY-07，不绘制额外焦点框/底线，仅保留真实焦点、键盘和恢复行为。因此本文只声明上述颜色/交互要求，不宣称满足完整 WCAG 2.2 或可视焦点标准。真正不可交互的 Disabled 控件可按 §6.2 豁免普通文字最低对比度；只读内容不能豁免。

本方案的关键前景/背景组合按 WCAG 相对亮度公式设计，包括：

-   `onPrimary` / `primary`
-   `onPrimary` / `primaryHover`
-   `onPrimaryContainer` / `primaryContainer`
-   `onSecondaryContainer` / `secondaryContainer`
-   `text` / `background`
-   `text` / `surface`
-   `textMuted` / `surfaceAlt`
-   `textMuted` / `surface`
-   `textMuted` / `surfaceHover`
-   `primaryText` / 各种实际表面和任务底色
-   `border` / `surface`
-   `border` / 控件外侧 `background`、`surfaceAlt`、`surfaceHover`
-   各自 `onSuccess/onWarning/onDanger` / 语义实心背景及 hover/pressed
-   `success/warning/danger` / 对应软容器及任务底色

实施时仍需对实际颜色组合、透明度叠加和共享状态派生运行自动化颜色检查；系统缩放及实际显示/交互交给用户手工验证。不要把本表设计值当作免检保证，也不要自动操作用户桌面来验收。

### 8.1 对比度测试建议

在主题纯 Rust 测试中遍历 7 个主题 × 2 种模式，从正式生产色板取值，不复制第二套测试色值，也不创建/操作窗口：

1.  `text` 在 `background/surface/surfaceAlt/surfaceHover` 及任务三态/逾期底色的 default/hover/pressed 上达到 7:1。
2.  `textMuted`、`primaryText` 在上述实际底色上达到 4.5:1；任务信息的既有语义派生色一并覆盖。
3.  主按钮和语义按钮的 default/hover/pressed 标签达到 4.5:1，分别使用正确的 `onX`。
4.  选中导航、日期和文字选区的 `onPrimaryContainer`，标签的 `onSecondaryContainer`，以及软语义容器前景满足对应文字要求；正文用途仍按 7:1。
5.  重要 `border` 对控件内侧和外侧背景达到 3:1；非文字标记、开关滑块及进度对实际轨道达到 3:1，装饰分隔/窗口外沿不混入这一断言。
6.  透明背景按实际承载表面计算；有透明度叠加时先合成。共享明度派生使用当前 Slint 的 `Color::darker/brighter`，不以任意 RGB 减值假装相同算法。
7.  对 ThemeId/ThemeMode 默认、非法值、系统解析失败、两个偏好独立预览/回滚、请求代次、恢复默认和冷重建状态做单元/真实 SQLite 集成测试。

系统缩放、实际文字渲染、鼠标/键盘、IME/选区和视觉可辨识性由用户手工验收；Agent 只做颜色/状态逻辑、静态接线、编译和自动测试，不用 SendKeys、截图或鼠标模拟替代用户验证。编译通过不等于十四套 UI 验收通过。

### 8.2 v1.1 配色修订记录

2026-11-22 审阅先修映射：`info` 容器文字改为 `onPrimaryContainer`，非实心强调文字新增 `primaryText`。同时只调整下表 16 个基础色值，保留全部主色、悬停主色、主题容器、背景、表面与主文字设计；这是待最终审阅的文档色值，不是已实现的 UI。

| 主题 | 模式 | 角色 | v1.0 | v1.1 |
| --- | --- | --- | --- | --- |
| 清新薄荷 | Light | `textMuted` | `#58736A` | `#546F66` |
| 清新薄荷 | Light | `border` | `#778F85` | `#738B81` |
| 清新薄荷 | Dark | `border` | `#5B7B70` | `#6E8E83` |
| 商务深蓝 | Light | `textMuted` | `#586C82` | `#55697F` |
| 商务深蓝 | Light | `border` | `#8296AE` | `#71859D` |
| 商务深蓝 | Dark | `border` | `#7189A3` | `#768EA8` |
| 活力琥珀 | Dark | `border` | `#92764F` | `#9B7F58` |
| 醒目珊瑚 | Dark | `border` | `#A26A74` | `#A9717B` |
| 灵感紫罗兰 | Light | `textMuted` | `#706480` | `#6C607C` |
| 灵感紫罗兰 | Dark | `border` | `#817195` | `#89799D` |
| 极简石墨 | Light | `textMuted` | `#5D6978` | `#5A6675` |
| 极简石墨 | Light | `border` | `#8793A2` | `#768291` |
| 极简石墨 | Dark | `border` | `#788697` | `#7F8D9E` |
| 经典亮蓝 | Light | `textMuted` | `#586D8D` | `#546989` |
| 经典亮蓝 | Light | `border` | `#778DB5` | `#6E84AC` |
| 经典亮蓝 | Dark | `border` | `#6D89B5` | `#7490BC` |

修订前的典型问题：经典蓝浅色 `primary/surfaceHover` 为约 3.98:1，`primary/primaryContainer` 为约 4.13:1，薄荷浅色后者为约 4.33:1；这些问题通过语义配对修正，而非更换保留的品牌主色。边框需考虑控件外侧背景；`textMuted` 的 hover 组合不能只测白底。

**本轮已自动核验（仅文档数据）：** 直接读取本文色板及固定业务/语义颜色，以 WCAG 相对亮度公式检查 14 套的 **1,106 个静态对比度断言，全部通过**；并对照修订前文档确认基础色仅改上述16项，所有主色/主色悬停值均未变。范围为四个普通背景、四个任务默认底色、主题/语义前景配对、进度/标记及装饰性窗口边缘，不含真实控件渲染、透明度合成和 hover/pressed 派生运算。

| 静态检查组 | 本轮最低对比度 | 要求 |
| --- | --- | --- |
| `text` / 普通及任务默认底色 | 8.747:1 | ≥7:1 |
| `textMuted` / 普通及任务默认底色 | 4.621:1 | ≥4.5:1 |
| `primaryText` / 普通及任务默认底色 | 4.839:1 | ≥4.5:1 |
| `border` / 普通及任务默认底色 | 3.068:1 | ≥3:1 |
| 主按钮/主题容器标签配对 | 4.814:1 | 按用途≥4.5:1；正文容器用途另按7:1检查 |
| 语义实心默认前景配对 | 6.536:1 | ≥4.5:1 |

经典蓝浅色文字按钮换为 `primaryText/surfaceHover` 后为约 **5.11:1**，info 文字换为 `onPrimaryContainer/primaryContainer` 后为约 **8.63:1**。后续仍必须从正式生产色板执行 §8.1 的 Slint 状态/合成检查，并由用户手工验收十四套界面；以上文档计算不代表 Rust 单元测试、编译、控件换肤或 UI 验收已经完成。

------------------------------------------------------------------------

## 9. Rust + Slint 实现建议

本规范面向原生桌面 UI。主题系统应由 Rust 侧统一管理数据和模式解析，Slint
组件消费解析后的颜色属性。不要为了主题切换引入 WebView，也不要在每个
`.slint` 组件里各自维护一套颜色常量。

### 9.1 建议的数据模型

概念按现有 workspace 分层：`ThemeId` 是 core 的纯数据设置枚举；明暗偏好复用已有 `ThemeMode`。颜色结构属于 UI，下面的 `Color` 表示 `slint::Color`，禁止因此让 core 引入 Slint。`ResolvedMode` 如有必要可在 UI/app 解析层定义，也可继续复用现有布尔实际模式，不重复持久化。

``` rust
// fastnote-core：新增纯数据枚举，实际需遵循公共 API 文档和序列化规范。
enum ThemeId {
    Mint,
    Navy,
    Amber,
    Coral,
    Violet,
    Graphite,
    ClassicBlue,
}

// 明暗偏好复用 fastnote_core::ThemeMode::{System, Light, Dark}，不另造 AppearanceMode。

// fastnote-ui / app 解析边界；以下 Color 为 slint::Color。
enum ResolvedMode {
    Light,
    Dark,
}

struct ThemePalette {
    primary: Color,
    on_primary: Color,
    primary_hover: Color,
    primary_container: Color,
    on_primary_container: Color,
    secondary: Color,
    secondary_container: Color,
    on_secondary_container: Color,
    background: Color,
    surface: Color,
    surface_alt: Color,
    surface_hover: Color,
    text: Color,
    text_muted: Color,
    border: Color,
    divider: Color,
}

struct SemanticPalette {
    success: Color,
    on_success: Color,
    success_container: Color,
    warning: Color,
    on_warning: Color,
    warning_container: Color,
    danger: Color,
    on_danger: Color,
    danger_container: Color,
}

struct ThemeExtensions {
    primary_text: Color,
    window_border: Color,
    overlay: Color,
    shadow: Color,
    task_todo: Color,
    task_progress: Color,
    task_done: Color,
    task_overdue: Color,
}
```

以上为结构示意。实际类型、颜色构造方式和 Slint 绑定方式应以项目当前 Rust
/ Slint 版本和现有代码结构为准。

七个稳定设置值依次为 `mint`、`navy`、`amber`、`coral`、`violet`、`graphite`、`classic_blue`，中文名称只用于界面，不存为身份。ThemeId 默认 `classic_blue`，ThemeMode 默认 `system`；严格解析，不接受 RGB、中文名称或未登记别名。

### 9.2 主题解析流程

推荐流程：

``` text
读取 SQLite 已确认用户设置，叠加各键仍有效的入队预览
    |
    v
ThemeId + 既有 ThemeMode
    |
    v
解析系统外观（仅 appearance_mode = system 时）
    |
    v
得到 resolved_mode（light / dark）
    |
    v
根据 theme_id + resolved_mode 选择 ThemePalette
    |
    v
组合同模式的 SemanticPalette + ThemeExtensions
    |
    v
在 UI 线程更新所有已实例化顶层组件的 ShellPalette 和控件皮肤
    |
    v
已有组件绑定刷新；未创建/未挂载页面在下次显示前取最新色板
```

标准 `Palette.color-scheme` 与有效模式同步，但不代表其只读颜色可由 Rust 写入。颜色选择/派生在 UI 层集中维护；app 只负责偏好、系统事件、预览与提交结果装配；DB 工作线程负责设置读写，禁止主题解析直接执行 IO 或新建业务查询。

### 9.3 持久化配置

在现有 SQLite `app_settings` 中只持久化用户选择，不存颜色表或有效模式，不新增 JSON 配置文件。新增键须同步唯一的 [ARCH-04 §7.3](../00-architecture/04-storage-and-data.md) 注册表：

| 配置键 | 设计概念 / Rust 类型 | 默认值 | 合法值 |
| --- | --- | --- | --- |
| `appearance.theme_id`（新增） | `theme_id` / `ThemeId` | `classic_blue` | `mint/navy/amber/coral/violet/graphite/classic_blue` |
| `appearance.theme`（既有） | `appearance_mode` / `ThemeMode` | `system` | `system/light/dark` |

-   `appearance.theme` 保留原有含义和值，禁止把它改存主题身份或另建 `appearance_mode`、`general.theme_mode` 等键。
-   `resolved_mode` 根据当前系统状态计算，色板由 UI 内置数据提供，不持久化复制结果；本功能无需新表或 schema 版本迁移。
-   成功读取后遇到缺失/非法主题身份，运行时回退 `classic_blue`；缺失/非法明暗值回退 `system`，不因回退自动覆盖原行。未知键/未知身份字符串保留，只有用户明确修改或恢复默认才写对应规范键。
-   设置读取本身失败不能伪装默认快照、开放写入或覆盖数据库；沿用既有错误/重试和不可写状态。
-   成功入队后立即预览，事务成功才更新确认快照；队列满/不能入队不预览，写失败回滚受影响键并显示 inline error＋Toast。两个偏好的预览、请求代次和确认值独立，某一键的失败或旧回包不能清掉另一键的新预览。
-   离开设置页不取消已入队写入，完成/失败仍更新全局状态并反馈；不新建第二个写连接、业务通道或持久化线程。
-   「恢复外观默认」将 `appearance.theme_id=classic_blue` 纳入原有同一外观事务，连同明暗 `system`、密度 `comfortable`、球尺寸 `48`、闲置不透明度 `90`、周起始日 `monday` 一起恢复；提交成功一次性应用，失败全部保持原确认值和预览。
-   恢复默认不改通用设置、悬浮球位置或业务数据；恢复/导入后设置重载遵循既有 DATA/SET 流程，不擅自改变交换格式。自定义主题不在本次范围。

### 9.4 组件接入原则

1.  建立唯一的主题数据源或主题管理器。
2.  将解析后的颜色令牌暴露给 Slint UI。
3.  组件只引用令牌，不直接引用某个主题的 HEX 色值。
4.  公共组件（Button、Input、Checkbox、Card、Dialog、Menu
    等）及文本/滚动皮肤先完成接入，复用已有 ActionButton、TaskField、TaskStyle 等入口，不另造平行组件库。
5.  页面级组件再复用公共组件的语义令牌。
6.  搜索并清理业务组件中遗留的硬编码主题色。
7.  图标、SVG、绘制内容也应尽可能消费主题令牌。
8.  图片、品牌 Logo
    等确实不应随主题改变的资产，可以保留固定颜色，并在代码中说明原因。

**D-THEME-09：标准控件换肤是必要工作，不是假定存在的 Palette API。** 已核对当前 Slint 1.18.1 内置 `widgets/fluent/style-base.slint`：标准 `Palette` 的背景/前景/强调/文字选区/边框均为 `out property`，公开可修改项是 `color-scheme`；Fluent `LineEdit`、`TextEdit`、`ScrollView` 内部依赖 `FluentPalette`，它们不会随 `ShellPalette` 自动采用七套颜色。

-   用户允许后续在项目内封装/实现等效公共控件皮肤；优先使用稳定公开接口与 Slint 文本/滚动基础能力，不修改依赖缓存、操作系统强调色或引用私有样式接口作为稳定契约。
-   输入皮肤须保留 Slint 原有文本引擎和可用行为：IME 组合/候选、光标、文字选区、复制剪切粘贴、撤销、键盘、只读/禁用、焦点/恢复及失焦保存。禁止改成只会画字的假输入框或通过遮盖正文伪装换肤。
-   滚动皮肤保留滚轮、拖动、键盘、视口/偏移、虚拟列表和恢复契约；不得为换肤把长列表全部实例化。
-   先验证公共组件的编译/接线和用户真实交互，再接业务页；未完成输入、选区或滚动条换肤时，只能报告部分接入，不能把标准明暗同步当作完整七主题交付。
-   Rust 需要注入的自定义全局颜色暴露为项目可写属性；保留每个顶层组件的 `Palette.color-scheme` 同步，不调用不存在的标准颜色 setter。改标准文本皮肤的权限只限主题兼容，不授权重做编辑器、格式工具栏或业务交互。

### 9.5 兼容现有主题

-   默认主题身份保持 `classic_blue`，默认明暗仍为既有 `system`，不得因新增六套主题改成默认强制浅色。
-   Light 模式主色必须保留 `#2E6BE6`。
-   当前项目只存 `appearance.theme` 三态，主色是代码常量，没有已登记的旧 RGB 配置。旧库缺失 `appearance.theme_id` 时直接按默认身份解析，不猜测或扫描未知 RGB 键做迁移。
-   经典蓝其它颜色按新色板升级，已有 `system/light/dark` 偏好不改写；升级后的首次显示使用该偏好对应的新经典蓝色板。
-   不把旧主色复制到全部颜色角色，不清理未知配置，不新增无依据的 schema/RGB 迁移。配置默认、非法值、失败回滚和数据库重开须测试。

------------------------------------------------------------------------

## 10. 推荐代码组织方式

沿用五个 crate 的单向依赖，以下路径以项目当前入口为基准，新增子文件按职责拆分，不要求机械照搬名称：

``` text
crates/
  fastnote-core/src/desktop/settings.rs   # ThemeId、既有 ThemeMode、设置 DTO/命令
  fastnote-store/src/settings.rs          # 同一 SQLite 仓储、事务、稳定键读写
  fastnote-platform/src/windows/theme.rs # 复用 Windows 系统明暗读取/通知
  fastnote-app/src/desktop/theme.rs       # 唯一偏好/预览状态、代次、窗口投影
  fastnote-ui/src/theme.rs                # 扩展现有主题桥接入口
  fastnote-ui/src/theme/
    palettes/                            # 七套双模式色板，按主题/职责拆分
    semantic.rs                          # 全局语义色与固定扩展令牌
    resolver.rs                          # 纯颜色选择/派生，不执行 IO
    tests.rs                             # 直接测试正式色板，不操作窗口
  fastnote-ui/ui/palette.slint            # 扩展 ShellPalette 与兼容别名
  fastnote-ui/ui/components/              # 既有按钮、输入/滚动皮肤、反馈等
  fastnote-ui/ui/tasks/task-style.slint    # 任务业务特例和共享明度派生
  fastnote-ui/ui/settings/                # 通用与外观中的七套风格色卡
```

如果项目已有主题管理模块，应优先在原有架构上扩展，避免创建重复的主题系统。

core 不依赖 Slint/平台/IO；store 不引用 UI/app；UI 不直接读 SQLite。主题持久化放现有 store 和 app 命令流程，不在 UI 下新增 `persistence.rs` 直接读写配置。每个 Rust 文件遵循 ≤400 行、公共 API 文档、错误处理和测试规则。

存量 `ShellPalette` 属性可以作为绑定别名过渡，而不是再存一份色值：`canvas→background`、`subtle→surfaceAlt`、`hover→surfaceHover`、`selected→primaryContainer`、`text-primary→text`、`text-secondary→textMuted`、`accent→primary`、`on-accent→onPrimary`、`border-strong→windowBorder`（仅原有窗口边缘用途）、`danger-subtle→dangerContainer`（任务底色须单独迁到 `taskOverdue`）。危险按钮/任务勾选必须分别改用 `onDanger/onSuccess`；链接与状态文字改用 `primaryText`，不能机械复用背景别名。

------------------------------------------------------------------------

## 11. 设置界面建议

主题风格与明暗偏好是独立设置，但不要求在设置页重复提供两个控制区域。沿用既有设置分组和侧栏入口，不新建主题一级页面。

### 11.1 主题风格选择

在「通用与外观」的原主题色预留位置展示 7 个主题色卡；本文 Confirmed 且功能完成接入前仍保持原来的「后续开放」占位，不提前伪装可用。每个可用主题卡片至少展示：

-   主题名称；
-   主色；
-   主色容器；
-   背景色；
-   表面色；
-   当前选中状态。

色卡示例由对应候选主题在当前 `resolved_mode` 下的正式色板生成，允许展示候选色板作为预览内容，不属于业务组件散落硬编码色值；外侧控件及说明仍用当前主题。按 1024×680 最小窗口自适应换行，保留设置左分组栏，不横向溢出或另做大范围布局重构。

点击或 Enter/Space 选择主题后，成功加入现有保存队列即全局预览，并自动持久化 `appearance.theme_id`，不增加保存/取消按钮。事务成功才确认；失败只恢复该键的已确认值并显示 inline error＋Toast，按 §9.3 保护另一偏好和更新代次。

同一风格保存期间只禁用该键对应色卡及冲突的外观恢复操作，不阻塞其它设置、分组导航或返回。设置未加载、不可写或模态打开时按既有规则禁用；色卡保留中文标签、选中勾/状态，不额外画焦点框。

### 11.2 明暗模式选择

沿用主侧栏「设置」行右侧唯一的 36×36 图标按钮，按既有顺序循环：

-   跟随系统（`system`）
-   浅色（`light`）
-   深色（`dark`）

不在设置页新增分段按钮、单选组三选项或第二个模式入口。系统/太阳/月亮图标表示用户偏好，不是 `resolved_mode`；system 即使当前生效深色仍显示系统图标。点击/Enter/Space、实际焦点、保存中禁用、失败回滚、加载/模态规则沿用 SET-02，不因风格换肤重置主题身份。

设置页本身、侧栏模式按钮和所有可用设置控件消费当前主题令牌；允许 §3.2 的业务色、既有品牌和系统绘制例外，不保留无理由的固定蓝色样式。

------------------------------------------------------------------------

## 12. Agent 实施步骤

本文已 Confirmed、待确认问题已关闭，并在独立 `feature/themes` 分支按下列顺序实施。避免一次性改动大量页面，阶段结果先交用户查看，未经明确指示不提交/推送。

### 阶段 A：检查现状

-   检查项目现有主题设置、颜色常量、组件样式和配置持久化方式。
-   确认当前 Rust / Slint 版本和已有主题 API。
-   搜索硬编码颜色，区分主题色、语义色、品牌资产色和真正固定的颜色。
-   先输出改造计划，不要直接删除现有颜色定义。
-   核对标准 Palette 的只读颜色、输入/选区/滚动换肤接口、所有顶层实例和冷驻留投影路径；复用现有主题、设置、通知和测试入口。

### 阶段 B：建立主题基础设施

-   只新增必要的 `ThemeId`，复用已有 `ThemeMode`、实际明暗解析和预览状态；`ResolvedMode` 若有必要才定义，不重复持久化。
-   建立 7 × 2 色板。
-   建立独立的语义状态色。
-   接入 §3.2 扩展令牌、纯解析器与现有设置仓储，保留 `appearance.theme`，新增 `appearance.theme_id`，不用独立 JSON 或 RGB/schema 迁移。
-   保留经典亮蓝浅色主色，采用新经典蓝色板；旧用户明暗偏好不变。先验证颜色/默认值/非法值和真实 SQLite 往返、事务回滚。

### 阶段 C：接入公共组件

优先改造
Button、Input、Checkbox、Radio、Switch、Card、Dialog、Menu、Popover、Tooltip、Progress、Chip
等公共组件。

完成后先由用户检查公共组件双模式；对输入引擎、文字选区、滚动和无焦点装饰做兼容验证，不仅检查按钮。所有风格数据集中实现，先以经典蓝的双模式验证接线和交互，再遍历其它主题，未验证部分明确记录。

### 阶段 D：接入业务页面

-   侧边栏、顶部工具栏、任务列表、任务详情。
-   日历和日期选择器。
-   计划板、拖拽区域和状态标签。
-   小记目录/列表、源码编辑/文字格式预览、既有快速捕获。
-   日记月/周列表、编辑/预览、已有图片附件/查看器和任务回顾；用户图片内容保持原样，不进行主题染色。
-   设置五个分组、现有数据管理/关于及其它已接入页面，不能只改主题选择卡。
-   空状态、加载状态、错误状态。
-   自绘标题栏、主色圆形底色悬浮球、自绘入口菜单和其它已有自绘顶层窗口；Windows 原生托盘菜单/系统文件对话框和固定品牌图标按明确例外处理。
-   检查可见、隐藏及未创建/卸载状态，不为了换肤建窗、预取或丢失业务会话。

### 阶段 E：设置界面和系统模式

-   实现 7 种主题选择。
-   沿用侧栏唯一的 System / Light / Dark 循环入口和现有 Windows 事件监听。
-   实现两个键的独立即时预览、自动持久化、最新请求保护和失败回滚；将风格身份纳入外观原子恢复默认。
-   测试操作系统外观变化时的自动更新。

### 阶段 F：检查和验收

-   全量搜索组件中的硬编码颜色。
-   检查 14 套配色是否都能完整显示。
-   检查 Hover / Pressed / Disabled、实际 Focus 与恢复，确认没有重新加入焦点框/底线，错误边框仍可见，无持续动画。
-   运行对比度检查。
-   检查设置重启后是否保留。
-   检查主题切换过程中是否有闪烁、短暂错误配色或组件状态丢失。
-   Agent 运行正式色板/逻辑/仓储测试及 `scripts/test.ps1`；用户按清单运行桌面应用验证十四套外观、IME、选区、滚动、窗口冷热重开及键盘。不得以编译通过代替外观验收。

------------------------------------------------------------------------

## 13. 验收标准

### 功能验收

| 编号 | 验收标准 |
| --- | --- |
| AC-THEME-01 | 提供七个稳定主题身份及中文名称，每种有独立 Light/Dark 色板，与 §4/§5/§3.2 一致。 |
| AC-THEME-02 | 侧栏保留唯一的明暗循环图标入口，设置页只提供风格色卡；模式图标表示偏好而非实际明暗。 |
| AC-THEME-03 | 主题及模式成功入队后 120ms 内全局预览，无需重启，不重置另一偏好。 |
| AC-THEME-04 | system 跟随现有 Windows 通知；手动明暗不被系统变化覆盖，回到 system 重新读取，读取失败只回退当前风格浅色。 |
| AC-THEME-05 | 两个偏好保存于同一 SQLite 设置流程，重开/重启保留；不新增 JSON、主题专用连接/线程或 schema 迁移。 |
| AC-THEME-06 | 旧库缺失风格键使用经典蓝且保留已有明暗；缺失/非法值运行时回退，不覆写未知配置或猜测 RGB 迁移。 |
| AC-THEME-07 | 不能入队不预览，保存失败回滚相关键并显示 inline＋Toast；旧回包/另一键结果不覆盖新意图，离页不丢失结果。 |
| AC-THEME-08 | 恢复外观默认在同一事务恢复经典蓝、system 和既有其它外观默认；失败无部分重置，不改通用设置、球位置或业务数据。 |
| AC-THEME-09 | 所有已有自绘顶层实例独立同步，冷驻留不为主题创建主窗/业务页；模式变化不续期热缓存。 |
| AC-THEME-10 | 隐藏恢复及回收重建的第一帧使用最新配色，不发起隐藏业务重查。 |
| AC-THEME-11 | 切换主题/模式不丢失路由、滚动、任务/日期选择、文本选区、未保存草稿或现有编辑保存行为。 |
| AC-THEME-12 | 经典蓝浅色主色固定 #2E6BE6，其余采用新色板；保留旧用户明暗偏好，不把「兼容」误解为旧灰阶全不变。 |

### 视觉验收

| 编号 | 验收标准（由用户手工验证） |
| --- | --- |
| AC-THEME-13 | 十四套下五个业务页、设置、标题栏、弹窗/菜单和公共控件层级协调；输入正文/占位/选区与滚动条也已换肤，不只同步标准明暗。 |
| AC-THEME-14 | 任务保留三态和逾期优先底色、选中不覆盖；标题中性、删除线及已有分区/日期分组不变，跨今日/计划板/日历一致。 |
| AC-THEME-15 | 完成勾选、完成数及 100% 进度为成功语义；危险/关闭、高中低优先级及归属信息遵守既有业务区别，不随风格变成另一语义。 |
| AC-THEME-16 | 点击/Tab 后无额外焦点框、底线或任务选中描边；IME、光标、选区、撤销、剪贴板、Tab/Enter/Space/Esc 与焦点恢复仍正常，错误边框未被遮盖。 |
| AC-THEME-17 | 悬浮球圆形底色跟随当前 primary，保持既有明暗品牌图片及 SET-02 的闲置缓降/交互恢复规则；中性窗口边缘、固定业务色、原生托盘/系统对话框及固定品牌资产按例外正确保留。 |
| AC-THEME-18 | 1280×800、1024×680 和系统缩放下色卡及界面不溢出；hover/pressed/disabled 可辨认、深色有层次、无闪烁/持续动画，无未注明的固定主题色残留。 |

### 代码验收

| 编号 | 验收标准（Agent 自动检查/评审） |
| --- | --- |
| AC-THEME-19 | 色板/扩展/业务色集中维护，组件只消费语义令牌；旧属性只保留绑定别名，固定色例外有理由，不存在平行数据源。 |
| AC-THEME-20 | core 只有纯数据类型/规则，UI 颜色不进入 core；现有 store/app/platform 分工与依赖方向、UI 线程更新及有界通道不变。 |
| AC-THEME-21 | 从正式生产色板遍历十四套实际组合，正文≥7、普通文字≥4.5、重要非文字≥3；覆盖任务/按钮状态派生、软容器和实际相邻背景，不豁免可阅读的只读内容。 |
| AC-THEME-22 | 默认/非法值、系统失败、双键独立预览与代次、真实 SQLite 往返/回滚、外观原子恢复和冷重建状态有自动测试；不使用真实用户内容或真实时间作测试数据。 |
| AC-THEME-23 | 项目内等效控件皮肤编译/接线正确，不调用标准 Palette 的只读颜色 setter，不修改依赖缓存/系统强调色或牺牲文本和滚动引擎。 |
| AC-THEME-24 | 代码实施后 `scripts/test.ps1` 通过；交付实际文件/接入矩阵、自动结果、3–6 项手工验证清单及未覆盖项。自动检查不替代 AC-THEME-13～18 的用户验收，未覆盖控件不能记完整交付。 |

------------------------------------------------------------------------

## 14. 给开发 Agent 的执行指令

请将本文件作为主题系统的设计依据。开始编码前先检查现有项目结构、Rust /
Slint 版本和当前主题实现。

实施时遵循以下要求：

1.  不要只把七套 HEX
    值写进配置文件就算完成；必须实现统一的语义颜色角色和组件映射。
2.  不要把 Light 色板简单反转为 Dark 色板；直接使用本文定义的 14
    套色板。
3.  不要在每个组件中硬编码某一主题的颜色。
4.  不要将成功、警告、错误颜色跟随主题主色变化。
5.  经典亮蓝 Light 主色必须保持 `#2E6BE6`，其余经典蓝颜色采用本文新色板；默认身份为经典蓝，默认明暗仍为 system，不能把浅色品牌值强制用于 Dark。
6.  优先重构公共组件，再接入业务页面。
7.  先完成一套主题的双模式端到端验证，再扩展到其余主题。
8.  不要为了主题功能引入 WebView；沿用项目现有的 Rust + Slint 原生架构。
9.  如果项目当前实现与本文结构不一致，优先适配现有架构，但必须保留本文定义的颜色语义和视觉规则。
10. 完成后提供改动文件清单、主题解析流程、组件接入情况、测试结果和仍未覆盖的页面。
11. 复用 ThemeMode、SQLite appearance.theme 和现有 Windows 监听；仅新增已登记的 appearance.theme_id，不做无依据的 RGB 迁移或独立配置文件。
12. 保留无焦点框、侧栏唯一明暗入口、即时保存及失败回滚、任务状态/风险优先；悬浮球只让圆形底色跟随主色，保持既有 Logo 图片及 SET-02 交互/缓降规则，主题不授权新增业务功能或重做布局。
13. 标准 Palette 颜色不可公开写入；公共输入/选区/滚动等效皮肤属于完整交付范围，保留文本引擎、IME、选区、撤销及滚动行为，先验证再接页，不修改依赖缓存或系统颜色。
14. 遵循 Confirmed 和用户提交门禁；本文已于 2026-12-05 确认，可在 `feature/themes` 开发，未经用户明确指示不提交/推送。

**最终交付不是一个主题选择器，而是一套统一、可维护、可测试的 7 主题 ×
双模式设计系统。**

------------------------------------------------------------------------

## 15. 参考原则

-   WCAG 2.2：文本和非文本 UI 对比度要求。
-   Material Design 3：语义化颜色角色、Light / Dark
    色彩方案和容器色的组织思路。

本文件中的具体色值是本项目的主题设计规范；参考设计体系用于组织方法，不意味着必须引入对应
UI 框架。

------------------------------------------------------------------------

## 16. 已确认方向与待确认门禁

### 16.1 2026-11-22 question 决策记录

| 编号 | 用户选择 | 影响 |
| --- | --- | --- |
| D-THEME-01 | 继续不画焦点框 | 保留 D-TODAY-07 和真实键盘/恢复机制，不声明完整可视焦点无障碍合规。 |
| D-THEME-02 | 保留侧栏单一明暗入口 | 设置页只新增风格色卡，不重复三选项。 |
| D-THEME-03 | 点击即预览并自动保存 | 入队预览、提交确认、失败回滚，无保存/取消按钮。 |
| D-THEME-04 | 保留现有任务业务特例 | 固定三态/逾期底色、选中不覆盖、完成 success、既定信息/优先级映射。 |
| D-THEME-05 | 采用文档的新经典蓝 | 仅浅色品牌主色兼容旧值，其余采用新色板，明暗偏好不变。 |
| D-THEME-06 | 同日后续修订为主色圆形底色 | 原 surface 方向由后续球体视觉 question 修订：圆形底色使用当前主色＋已有彩色/反色 Logo，不改结构、Logo 内部底板或品牌图片。 |
| D-THEME-07 | 先修映射，必要时微调 | 补 primaryText/info 正确配对，仅调整低对比辅助文字/边框，记录所有改值。 |
| D-THEME-08 | 同步修订关联规格，仍为 Draft | 复用现有 SQLite/ThemeMode，新增风格键并纳入外观恢复；本轮只改文档、不开发、不提交。 |
| D-THEME-09 | 纳入公共控件换肤 | 允许项目内等效皮肤，保留 Slint 文本/滚动引擎及交互，不以标准明暗同步冒充完整七主题。 |

**同日后续的独立确认范围：** SET-02 §3.3 的球体圆形底色跟随已接入的主色，以及闲置满3秒后600ms缓降/交互立即恢复100%，可在当前设置分支实施。2026-12-05 完整七主题规格已确认并进入 `feature/themes` 实施；D-THEME-08 最初记录的 Draft 状态已由 Q-THEME-10 的关闭取代。

### 16.2 已关闭问题

| 编号 | 问题 | 结论 |
| --- | --- | --- |
| Q-THEME-10 | 本轮 v1.1 全文、16 个色值微调及关联规格是否完成最终审阅，可将 THEME-01 改为 Confirmed？ | 2026-12-05 用户明确确认，THEME-01 转为 Confirmed；实现已合并 `main`，用户同日确认十四套 UI、输入/选区/滚动皮肤与键盘/冷热重开手工验收通过。验收记录见 QA-01 §9。 |
