# ADR-0019：受保护路径的授权提示

| 项 | 内容 |
|---|---|
| 状态 | 已确认（业主于 2026-12-06 选择推荐方案） |
| 日期 | 2026-12-06 |
| 关联 | [OQ-08](../oq.md)、[requirement.md](../requirement.md) 的 FR-E-08/FR-E-09、[roadmap.md](../roadmap.md) 的 R-02 |

## 1. 背景

macOS TCC 对受保护目录返回的错误码与普通权限不足相同，现有实现统一记为 `EntryErrorKind::PermissionDenied`。OQ-08 一直悬着是否对已知受保护路径给专门的授权提示。

## 2. 决定

1. 在 macOS 上，权限错误发生在 `~/Desktop`、`~/Documents`、`~/Downloads`、`~/Library/Mail` 或其子路径时，展示"去系统设置授权"的专门提示。这是已知清单，不声称覆盖所有 TCC 保护位置。
2. core 只新增纯判定 `is_known_privacy_protected_path(kind, absolute_path)`，不新增错误类别、不改数据库 schema、不改 `Display` 文案。
3. TUI 的错误列表与扫描失败 notice、CLI `scan` 的 `reason` 都追加授权提示。CLI 的 incomplete 结果通过读取本次扫描的错误明细判定；扫描根本身失败时用 watch 根路径判定。
4. 提示文案为 `grant access in System Settings > Privacy & Security`，分别放在 TUI 与 CLI 的文案集中模块。

## 3. 依据

- 业主选择了四处常见路径的清单，并要求 TUI 与 CLI 都提示。
- 清单来自 OQ-08 的 `~/Library/Mail` 举例与常见 TCC 场景；只做路径匹配，不尝试探测 TCC 状态，避免引入系统调用与不可逆授权动作。
- 保持 `EntryErrorKind` 与持久化结构不变：提示是展示派生值，旧快照也能按当前规则重新判定。
- 错误条目的 `path` 相对监控根，判定时必须与 watch 根拼接；扫描根不可访问时不产生条目错误，必须单独覆盖。

## 4. 后果

- 非 macOS 平台不会显示该提示；`cfg!(target_os = "macos")` 在 core 判定里收口。
- TUI 的 `ErrorListState` 增加 watch 根路径，避免渲染层重新查询 watchlist；渲染层仍只读取已形成的视图状态。
- CLI 的 JSON schema 不变，提示并入既有 `reason` 字符串。
- 未覆盖：未授权的真实 TCC 扫描、外置卷、清单外的受保护位置，以及 `~/Library/Mail` 之外的其他 `~/Library` 子目录。
