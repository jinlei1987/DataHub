# 本地数据库联调

本文记录开发者的隔离测试环境。使用客户端无需 Docker，以下示例依赖另行配置的本地 Compose 项目。Compose 路径在个人机器上通过 docker inspect 确认，不在仓库复制带密钥的配置。

```sh
cd "$HOME/docker"
docker compose --profile '*' config -q
docker compose up -d --no-deps postgres dm8 redis-guard
docker compose ps postgres dm8 redis-guard
```

|目标|本机端口|已验证|待验证|
|---|---|---|---|
|dev-mysql|3306|MySQL 8.0.46 JDBC、认证、常量查询|其他版本及 TLS|
|dev-postgres|5432|PostgreSQL 16.16 JDBC、认证、NULL、常量查询|跨 Schema、其他版本|
|dev-dm8|5236|DM 8.1.4.80 ARM，驱动、认证、元数据、DUAL 查询|大小写及兼容模式|
|dev-kingbase|54321|V8R6、JDBC 8.6.0、认证、目录、中文、NULL、常量查询|其他版本与 TLS|
|GBase 8a|由实例提供|独立表单和 URL 构造|驱动、服务端及 SQL 方言|
|GBase 8s|由实例提供|驱动加载及实例名校验|服务端及本地化参数|
|GBase 8c|由实例提供|独立表单和 URL 构造|驱动、服务端及 SQL 方言|
|dev-redis|6379|PING、SCAN 只读搜索|集群、哨兵|
|dev-redis-guard|26389|密码认证、五类单键删除与恢复、冲突保护、手动清除|钥匙串授权交互|
|dev-mongo|27017|认证、ping、空集合 find|副本集及分片发现|

新增 PostgreSQL 仅绑定回环，数据库 datahub，联调账号 datahub_reader。随机口令位于本机 ~/docker/postgres/secrets/reader，管理员口令在同目录的 admin。应用不自动读取这些文件。达梦启动参数从 ~/docker/dm8/dev.env 读取，开发实例使用 dm8 配置组，无自动重启。两者均为 dev，生产环境另行配置。不要将本机 Compose 配置和环境变量贴入工单。

专用回收测试实例使用 datahub-test 配置组，密码取自本机 ~/docker/redis-guard/redis.conf 的 requirepass。仅绑定回环地址，默认用户，DB 0。原 dev-redis 保持无密码配置，客户端禁用其删除功能。

## 驱动

0.4.0 起，在新建或编辑连接窗口点击「驱动版本」旁的「管理」即可导入单个独立 JAR，无需重新打包。确认可信前仅解析元数据，不执行候选包。请从可信渠道独立核实完整摘要。自定义驱动与内置驱动分开存放，切换默认项不改变已有连接。运行时只加载当前连接选择的驱动。详见[使用说明](guide.md#编辑连接和管理驱动)。

### 构建内置驱动

公开版设置 `DATAHUB_PUBLIC_BUILD=1`，仅附带 PostgreSQL JDBC 驱动。以下步骤适用于未设置该变量的本地开发构建。Java 17 子进程按目标组装独立类路径。基础依赖从 Maven 缓存或 Maven Central 加载，DM、KingbaseES、GBase 8s 优先读取本机指定版本缓存。自备厂商 JAR 时设置 DM_JDBC_JAR、KINGBASE_JDBC_JAR、GBASE8A_JDBC_JAR、GBASE8S_JDBC_JAR 或 GBASE8C_JDBC_JAR，重新运行 pnpm jdbc 和 pnpm test。缺失驱动会被标记，测试显示 SKIP。仅载入厂商可信包，本地开发构建可能含自用驱动，禁止作为公开发行包直接分发。

官方入口见 [金仓](https://www.kingbase.com.cn/download.html)、[南大通用](https://www.gbase.cn/download)、[达梦](https://eco.dameng.com/document/dm/zh-cn/app-dev/java-jdbc.html)。没有镜像时，避免给现有 Compose 添加无法拉取或未经核实的占位服务。

## 回滚本轮 Docker 变更

只停止新增服务，按需再移除已停止的三个容器并移除对应服务块。保留数据目录和密钥。原配置备份在 ~/docker/postgres/compose-before-datahub.bak，恢复前检查是否有其他后续变更。

```sh
cd "$HOME/docker"
docker compose stop postgres dm8 redis-guard
docker compose rm postgres dm8 redis-guard
```

## 数据传输联调

本机 Compose 的 datahub-transfer 配置组使用两个独立测试容器 dev-transfer-mysql 和 dev-transfer-pg，分别绑定回环端口 23306、25432，仅使用内存数据目录。不要存放需要保留的数据。数据库和用户均为 transfer_lab，密码由 Compose 在本机读取，仓库不提供真实口令。测试以随机名称创建临时表，验证双向 601 行数据、NULL、中文、小数、列顺序变化、密码错误、令牌重放以及末批冲突后的整批回滚。

在项目根目录执行以下本机联调命令。最后一条仅停止两台专用临时数据库。

```sh
source "$HOME/.cargo/env"
(cd "$HOME/docker" && docker compose up -d --wait --no-deps transfer-mysql transfer-pg)
(
  export DATAHUB_TRANSFER_MYSQL="$(awk -F= '$1=="MYSQL_PASSWORD"{print $2}' "$HOME/docker/datahub-transfer/mysql.env")"
  export DATAHUB_TRANSFER_PG="$(awk -F= '$1=="POSTGRES_PASSWORD"{print $2}' "$HOME/docker/datahub-transfer/pg.env")"
  export DATAHUB_RUN_ID="r$(uuidgen | tr -d '-' | cut -c1-10 | tr 'A-Z' 'a-z')"
  bash scripts/seed-editor.sh && (cd src-tauri && cargo test --locked editor_cycle -- --ignored)
  bash scripts/seed-transfer.sh && (cd src-tauri && cargo test --locked transfer_cycle -- --ignored)
)
(cd "$HOME/docker" && docker compose stop transfer-mysql transfer-pg)
```

## GBase 8s

当前联调优先 8s。验证过 JDBC 3.6.5_2L1_13 驱动加载及连接 URL 格式。适配包是 Kylin 10 SP2 aarch64 安装程序，不能直接用 docker load 导入。厂商许可确认和服务端实机连接需单独验证。安装器、授权内容和驱动保留在本机，不上传代码仓库。

## 人大金仓 KingbaseES V8

本机现有 Docker Compose 中的 `kingbase` 服务使用独立网络、外部命名卷 `dev-kingbase-data` 和本地 amd64 镜像，端口仅绑定 IPv4 回环地址。默认使用 Oracle 兼容模式、UTF-8 和 SCRAM 密码认证。临时授权有期限，续期请联系厂商。连接选择测试环境，主机使用 `localhost`，端口 `54321`，数据库 `test`。本机实测配套 JDBC 驱动传入数字回环地址会报 UnknownHostException，使用 localhost 可连接。

```sh
cd "$HOME/docker"
docker compose up -d --no-deps --wait kingbase
docker compose ps kingbase
# 单独停用实例，保留数据卷
docker compose stop kingbase
```

本机 Maven 驱动可用 `KINGBASE_JDBC_JAR` 指向厂商提供的 `kingbase8-8.6.0.jar` 替换。重新执行 `pnpm jdbc && pnpm test` 验证驱动加载与 URL。安装介质为 Linux x86_64，Apple Silicon 需要 amd64 运行环境。介质、授权、账号和驱动均留在本机。

在已授权、监听本机 54321 的 dev 实例上，配置独立环境变量 `DATAHUB_TEST_KINGBASE_USER`、`DATAHUB_TEST_KINGBASE_DB`、`DATAHUB_TEST_KINGBASE` 后运行 `(cd src-tauri && cargo test --locked verify_kingbase -- --ignored)`，检查认证、元数据及常量查询。该测试不写入用户表。
