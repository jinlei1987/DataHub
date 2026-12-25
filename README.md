<p align="center">
  <img src="src-tauri/icons/icon.png" width="84" alt="OpsHub">
</p>
<h1 align="center">OpsHub</h1>
<p align="center">按项目管理数据库、SSH 主机与 Docker 的桌面运维工作台</p>
<p align="center">
  <a href="#下载安装">下载正式版 v0.8.0</a> ·
  <a href="#界面预览">界面预览</a> ·
  <a href="docs/guide.md">使用指南</a> ·
  <a href="docs/plan.md">开发计划</a> ·
  <a href="https://github.com/jinlei1987/OpsHub/issues">反馈问题</a> ·
  <a href="#投币支持">投币支持</a>
</p>

在一个项目里找到数据库、服务器和 Docker 引擎。先查容器日志，再打开 SSH 终端排查，切回查询页时，之前的结果还在。无需部署 OpsHub 服务端，打开内置「零售示例」即可离线试用。

**首次升级到 v0.8.0**　请先退出旧版并[备份工作区](docs/guide.md#升级与回退)。新版本采用项目密码。若要沿用旧密码和加密副本，首次设置时勾选导入，也可以稍后从项目旁的锁图标导入。[查看正式版更新说明](docs/0.8.0.md)

| 入口 | 可以做什么 |
| --- | --- |
| 项目空间 | 按项目和环境分组，分别展开「数据库」「服务器」「Docker」，点目录右侧的加号添加资源 |
| 数据库 | 多库切换、手动事务、表设计、数据对比、导入导出和 JDBC 备份恢复 |
| SSH | 双击服务器新开终端，同项目最多四个窗格，支持 SFTP、Linux 监控与快捷命令 |
| Docker | 容器详情、日志、资源趋势、Compose 服务更新、健康检查和发布记录 |
| AI 中心 | 配置 OpenAI 兼容接口或 Ollama，测试服务并手动发送对话内容 |

## 下载安装

以下安装包均为 **OpsHub v0.8.0**。安装包内含 Java 17，离线试用示例库无需安装 Java、Docker 或数据库服务。

| 平台 | 安装包 | 安装方法 |
| --- | --- | --- |
| macOS 13 及以上 · Apple Silicon | [下载 ARM64 DMG](https://github.com/jinlei1987/OpsHub/releases/download/v0.8.0/OpsHub-0.8.0-macOS-arm64.dmg) | 打开磁盘映像，将 OpsHub 拖到「应用程序」 |
| Windows · x64 | [下载 x64 EXE](https://github.com/jinlei1987/OpsHub/releases/download/v0.8.0/OpsHub-0.8.0-Windows-x64-setup.exe) | 运行安装向导，缺少 WebView2 时需联网安装该组件 |

[发布说明与源码](https://github.com/jinlei1987/OpsHub/releases/tag/v0.8.0) · [下载 SHA-256 校验文件](https://github.com/jinlei1987/OpsHub/releases/download/v0.8.0/SHA256SUMS.txt)

Mac 版使用本地临时签名，未经 Apple 公证。Windows 安装包未签名。系统可能提示无法验证开发者或发布者，请核对下载来源和文件校验值。

## 界面预览

三张截图来自同一个演示项目，使用内置示例库和模拟服务。点击图片可查看完整大图。

### 数据库

左侧分开浏览表和视图，右侧对照 SQL 和查询结果。订单金额、状态和下单时间都能直接在表格里查看。

![OpsHub 数据库全屏截图，展示零售示例的表与视图、订单 SQL 和查询结果](docs/screenshots/opshub-database.png)

### 服务器

在 SSH 终端查看应用日志，同时在下方观察 CPU、内存、磁盘和网络趋势，核对进程用量。

![OpsHub 服务器全屏截图，展示 SSH 终端、主机监控曲线和进程列表](docs/screenshots/opshub-server.png)

### Docker

从 Compose 分组中选中容器，在详情页核对端口映射、挂载权限和网络。切换标签可查看资源用量和最近 200 行日志。

![OpsHub Docker 全屏截图，展示 Compose 分组、容器状态、端口映射、挂载和网络](docs/screenshots/opshub-docker.png)

## 第一次打开

1. 在「演示项目」里展开「本地环境 → 数据库 → 零售示例 → 表」，打开 `orders` 查看订单。
2. 点击结果表头排序，或选中一块数据，右键复制为 JSON。示例数据保存在内存中，试用无需数据库账号。
3. 准备接入自己的数据库时，点「数据库」目录右侧的加号，选择类型，填入地址、端口和登录信息，先「测试连接」，再「创建并连接」。

点连接名右侧的「…」或右键连接名，选择「编辑连接」可以原地修改并保存。选择「移除连接」会在确认后移除本机配置和已记住的凭据，保留数据库中的数据。只想结束当前会话时选「断开」。

### 排查一次服务异常

1. 在项目下添加 Docker 引擎，按 Compose 分组找到容器。点「容器详情」核对端口映射，在「最近 200 行日志」里搜索报错。
2. 双击同一项目下的服务器，新开一个 SSH 标签。点「主机监控」看 CPU 和内存趋势，或用四分屏对照多台主机。终端命令会直接在远端执行。
3. 需要模型协助时，先把报错里的账号、地址和密钥去掉，再到「AI 中心」手动发送。OpsHub 不会自动把日志或查询结果发给模型。

[SSH 工作区](docs/guide.md#ssh-工作区) · [Docker 管理](docs/guide.md#docker-管理) · [AI 中心](docs/guide.md#ai-中心)

### 哪些数据库能直接连？

| 数据库 | 公开安装包 | 可用范围 |
| --- | --- | --- |
| PostgreSQL | 已带 JDBC 驱动 | 查询、表数据编辑、表设计、数据传输 |
| Redis | 直接连接 | 浏览键、查看 TTL、编辑字符串、受保护的单键删除和恢复 |
| MongoDB | 直接连接 | 文档查询、投影、排序、查看索引 |
| MySQL | 需导入 MySQL Connector/J | 查询、表数据编辑、表设计、数据传输 |
| 达梦 DM8、人大金仓 KingbaseES V8 | 需导入对应 JDBC 驱动 | 对象浏览、受限只读查询 |
| GBase 8a、8s、8c | 需导入对应 JDBC 驱动 | 8s 已验证驱动加载和地址格式，三个版本均待真库验证 |

**导入驱动**时，在「新建连接」中选好数据库类型，点「驱动版本」旁的「管理」，选择或拖入厂商提供的独立 JAR。核对来源、类名和摘要后点「信任并加载」。驱动会在本机执行，请只使用可信文件。「测试加载」检查驱动，「测试连接」才会登录数据库。详见[驱动管理与连接设置](docs/guide.md#编辑连接和管理驱动)。

## 常用操作

- **查询**　运行选区或当前语句，格式化 SQL，查看历史，按需加密保存查询。MySQL 和 PostgreSQL 支持受限写入预览和手动事务，直接执行的 SQL 不进入回收站。
- **看表**　按字段筛选、跨页排序、冻结或隐藏列。表头可同时显示字段名和注释，支持选区复制和 CSV 导出。
- **改数据**　从对象树打开有主键的普通表，新增或复制记录，双击单元格编辑，或按 `F2` 暂存同页多处修改，提交前核对差异。
- **设计表**　在网格内编辑字段名、类型、长度、精度、可空性、默认值和注释。多处修改可一起预览 SQL。可能截断数据或无法安全重建的变更会被拦截。
- **传输数据**　在 MySQL 和 PostgreSQL 之间按列映射，预检后逐表追加到已有目标表。单表最多 1 万行，目标须有主键。

[查看深色主题下的表设计页](docs/screenshots/design-dark.png)

| 快捷操作 | macOS | Windows |
| --- | --- | --- |
| 新建连接 / 新建查询 | ⌘N / ⌘T | Ctrl+N / Ctrl+T |
| 运行选区或全文 | ⌘Enter | Ctrl+Enter |
| 运行光标所在语句 | ⇧⌘Enter | Ctrl+Shift+Enter |
| 保存 SQL 文件或预览表设计变更 | ⌘S | Ctrl+S |
| 切换侧栏 | ⌘B | Ctrl+B |
| 恢复刚关闭的标签 | ⇧⌘T | Ctrl+Shift+T |

## 写入与恢复

「本地」「测试」「生产」只用于分组。**标为生产的连接也能写入**，请核对实际地址、库名和账号权限。只查数据时建议使用只读账号。

新建项目时设置密码，已有项目和演示项目首次使用时补设。默认长期记住验证通过的连接密码，可以取消。每个项目在本次启动中只需解锁一次，数据库、SSH 和 Docker 共享解锁状态。选择「锁定全部项目」会断开会话并重启。关键操作仍需确认。[了解项目密码和旧凭据导入](docs/guide.md#项目密码)

回收站保留 7 天。恢复和永久清除需要确认，退出期间到期的副本在下次启动时清理。**新增列不会自动删除，传输副本只用于对账，不能撤销已追加的行。** 重要变更前请另做数据库备份。详见[恢复条件和限制](docs/guide.md#删除保护与恢复)。

## 从源码运行

只使用客户端可跳过本节。开发环境需要 Node.js 24、pnpm 11.2.2、JDK 17、Rust 和平台编译工具。Mac 使用 Xcode 命令行工具，Windows 使用 MSVC 和 Windows SDK。

在全新检出的项目目录中执行以下命令。公开构建要求 `src-tauri/resources` 和 `jdbc-service/target/classes` 尚未创建，避免混入本地驱动。

```sh
pnpm install --frozen-lockfile
# macOS 终端执行下一行，Windows PowerShell 改用 $env:DATAHUB_PUBLIC_BUILD = "1"
export DATAHUB_PUBLIC_BUILD=1
pnpm jdbc
pnpm exec tauri dev
```

<details>
<summary>提交前检查与打包</summary>

沿用上一步生成的 JDBC 资源，关闭开发窗口后在项目根目录运行。界面测试使用 Chromium 和模拟的外部连接，真库验证另见[联调说明](docs/connections.md)。

```sh
pnpm test
pnpm build
pnpm exec playwright install chromium
pnpm test:ui
cargo test --locked --manifest-path src-tauri/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml driver_cycle -- --ignored
cargo clippy --locked --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
```

Mac 可运行 `pnpm exec tauri build --bundles app`。Windows 安装程序的完整构建步骤见 [Windows x64 工作流](.github/workflows/windows.yml)。用成功的构建编号运行[安装检查](.github/workflows/windows-install.yml)，可以在干净的 Windows 主机上验证安装和启动。本机调试厂商驱动和隔离库测试见[开发说明](docs/guide.md#本地开发与验证)。

</details>

[功能核对清单](docs/0.7.0.md) · [开发计划](docs/plan.md) · [提交问题](https://github.com/jinlei1987/OpsHub/issues)

反馈时请附上客户端版本、操作系统、涉及的功能和复现步骤。请遮挡地址、账号、密码和业务数据。

## 投币支持

如果 OpsHub 帮你省了时间，欢迎投币支持我继续开发。金额随意，完全自愿，不投币也可以正常使用全部功能。

用得顺手，给项目点个 Star，或者告诉我哪里还可以改进，也很有帮助。谢谢你！

| 微信支付 | 支付宝 |
| :---: | :---: |
| <a href="docs/support/wechat.jpg"><img src="docs/support/wechat.jpg" height="300" alt="微信支付收款码，点击查看原图"></a> | <a href="docs/support/alipay.jpg"><img src="docs/support/alipay.jpg" height="300" alt="支付宝收款码，点击查看原图"></a> |
