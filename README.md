# DataHub 0.2.0 · macOS 自用预览版

本机在项目目录运行 `open release/0.2.0/DataHub.app`。使用本地临时签名，未做 Apple 公证。应用自带 Java 17。内置零售示例可离线试用，外部连接由用户新建，不会自动读取 Docker 凭据。

## 当前能力

- 明暗主题、连接和对象搜索、标签页、面板缩放、选区运行、SQL 格式化、取消查询和最近 50 条会话历史。右上角月亮和太阳切换主题，设置保存在本机。退出后不保留编辑内容或查询历史。
- 表格预览、筛选、页内排序、复制和 CSV 导出。仅导出已获取的筛选结果。SQL 最多 500 行，MongoDB 最多 100 条，Redis 有限次 SCAN 抽样，可能看不到部分键。常见手机、身份证号码和密码字段做展示脱敏，无法覆盖所有别名和嵌套表示。
- 关系库查询编辑器仅开放受限的单条 SELECT 和对象浏览，生产标记的关系库禁用查询。使用只读账号，确认服务端权限和网络加密。客户端检查无法保证视图或用户定义表达式没有副作用。MongoDB 首行填集合名，后面填写 JSON 查询条件。Redis 输入 SCAN 模式，或通过专用确认流程删除一个键。
- 已对 MySQL、PostgreSQL、DM8、Redis、MongoDB 做联调。金仓、GBase 8s 仅验证驱动加载和 URL，8a、8c 待提供驱动。详见[联调说明](docs/connections.md)、[厂商资料清单](docs/vendor-request.md)和[后续计划](docs/plan.md)。表设计、同步、完整备份、导入、SSH 隧道、跨查询事务等尚未完成。

## 标签页

右键标签以它为操作对象，标签栏右端菜单以当前标签为操作对象。可关闭当前、其他、左侧、右侧或全部标签。支持中键关闭，修改过的标签带有圆点。批量操作只确认一次，取消时保留正在执行的查询。确认后请求停止对应查询，远端任务是否立即停止取决于驱动。

- ⌘ W 关闭当前，⇧ ⌘ W 关闭全部，⌘ T 新建查询。
- ⇧ ⌘ T 重新打开最近关闭的标签。仅在内存保留最近 20 个标签的查询文本和打开位置，不保留查询结果，不自动执行。断开连接会清空关联草稿。
- 关闭全部后保留原连接和空工作区。标签关闭保护不涵盖退出应用、关闭窗口或系统重启，请自行保存重要 SQL。

## 数据传输

打开两端连接后，在顶栏选择「数据传输」，依次选择源连接、源表、目标连接、目标表并预检。支持同一环境的本地或测试 MySQL 和 PostgreSQL 连接。每次复制一张普通表到已有表，按列名自动匹配，要求字段一一对应、类型兼容。目标 MySQL 表须为 InnoDB。拒绝系统表和检测到的目标端触发器、分区及规则。请确保账号能读取完整元数据，并使用无触发器、无副作用的普通表。暂不支持所有特殊类型、二进制列、自动建表和自定义映射。

预检最多 1 万行、20 万个单元格、128 列、400 万字符，任何一项超出上限均停止，不做部分导入。预检保留 5 分钟内存快照，不经过结果页脱敏。请先确认数据可以原样写入目标库。输入目标连接密码确认追加，单次令牌无法重放。发生主键冲突等写入错误时整批回滚。超时、连接中断或提交结果未知时请先核对目标表。**提交成功的数据不能通过回收站撤销。** 传输前请备份目标表。环境由连接配置指定，不能代替服务端授权。

## 删除保护与恢复

在本地或测试连接输入单条 `DEL 键名` 或点击 Redis 结果行的删除按钮。弹窗显示目标和影响范围，输入当前密码后通过新连接再次认证。仅支持带密码的 Redis 7+ 单机默认用户，需要 ACL DRYRUN、EVAL、DUMP、RESTORE 等权限。密钥保存在 macOS 钥匙串，SQLite 先写入加密副本再读回核验。执行删除前原子核对键值和过期时间。限制为字符串、列表、集合、有序集合、哈希，内存或序列化体积超出 1 MiB 时阻止删除。生产连接、无密码连接、批量删除、SQL DELETE、DROP 和编辑器中的其他写入暂不开放。

回收站按成功删除时间保留 168 小时。每分钟及启动和列表刷新时清理到期数据。退出期间到期的副本在下一次启动时清理。恢复和永久清除只弹确认框，无二次密码。恢复复用原连接认证，未记住密码且会话已失效时需先重新连接。恢复仅写入不存在的键，并从快照剩余 TTL 重新计时。恢复成功、永久清除或到期时清空本机密文，保留状态和时间记录。手动清除不可撤销。操作超时请先核查原键和待核实记录，避免重复执行。

连接配置和回收站在 `~/Library/Application Support/dev.datahub.desktop/workspace.sqlite`。请勿删除该文件和钥匙串中的 dev.datahub.recycle 项，否则可能无法恢复。数据库密码默认仅存在会话中，可勾选保存到钥匙串。应用仅保护通过本客户端执行的受支持操作。

## 本机构建和验证

使用 Node.js 24、pnpm、JDK 17、Rust 和 Xcode 命令行工具。在项目根目录执行。

```sh
source "$HOME/.cargo/env"
pnpm install --frozen-lockfile
# 若使用厂商提供的配套驱动，预先设置 GBASE8S_JDBC_JAR 为本地 JAR 的绝对路径
pnpm jdbc
pnpm test
pnpm build && pnpm test:ui
(cd src-tauri && cargo test --locked && cargo clippy --all-targets -- -D warnings)
pnpm desktop
```

运行 `pnpm bundle` 生成 `src-tauri/target/release/bundle/macos/DataHub.app`。如需本机临时签名，在启动前执行以下命令。

```sh
app="src-tauri/target/release/bundle/macos/DataHub.app"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --deep --strict "$app"
```

本地真库测试独立于常规测试。仅在专用 dev-redis-guard 上运行下面的恢复测试，使用自动过期随机测试键、临时 SQLite 和测试专用内存密钥，未覆盖 macOS 钥匙串授权弹窗。UI 测试使用模拟 IPC，服务层另有真实数据库集成测试。

```sh
(cd src-tauri && DATAHUB_GUARD_PASSWORD="$(awk '/^requirepass /{print $2}' "$HOME/docker/redis-guard/redis.conf")" cargo test --locked redis_recycle_cycle -- --ignored)
```

[图标备选预览](docs/icons/options.png)展示了不同主题和尺寸，默认轨道 D。

回滚时先核查回收站中仍需恢复的数据，退出应用，保留本地 SQLite、钥匙串项与 Docker 数据目录，再换回原客户端。新增容器可按[联调说明](docs/connections.md)单独停止。没有修改既有数据库表结构。
