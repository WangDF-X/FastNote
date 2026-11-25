# `.fnzip format_version=1` 固定样例

- `v1-store.hex`（1,990 B）和 `v1-deflate.hex`（1,574 B）分别使用 Store、Deflate 保存所有文件；显式目录始终使用 Store。
- 样例在 2026-11-24 由 Python 3.11 标准库 `zipfile` 生成并冻结，不使用 `rawzip` writer，因此可以独立检查本地头 CRC/大小、UTF-8 标志与第三方 ZIP 互通。运行 Rust 测试不需要 Python。
- ZIP 时间固定为 `2026-11-24 10:00:00`；普通文件使用 Unix regular-file 属性，目录使用 directory 属性；无 extra field、注释或 descriptor。
- 内容是假的 `工作/固定样例.md`：一层虚拟目录、一个小记，保留 CRLF、空行、中文、Markdown 和尾随空格；其它业务数据为空。`data/settings.json=[]` 导入使用已注册默认偏好。
- `.hex` 只是一种便于 patch 和 Review 的无损文本存储；测试解码后作为完整 `.fnzip` 导入，并确认源字节不变。首个格式尚未发布；正式发布后样例只读保留，后续版本另加样例，不覆盖历史内容。
