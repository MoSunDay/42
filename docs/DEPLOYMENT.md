# 《仙盟斩道》单机 / 局域网 / 公网部署与运维手册

本文档面向本地试玩、局域网双端联机、浏览器 WASM 秒开托管、千人 Agent 生态接入及正式服运维。全栈 100% 纯 Rust 构建，无外部数据库服务依赖（内置 SQLite WAL 权威持久化），解压发布包后 **5 分钟内即可启动开服**。

---

## 1. 一键构建发布包（源码环境）

```bash
# 离线一键打包（Native 服务端/客户端/CLI/模拟/压测 + Browser WASM + 程序化蓝图包）
./scripts/package.sh

# 如需自动安装缺失的 wasm32-unknown-unknown target
./scripts/package.sh --online
```

产物位于 `dist/release/xianmeng-zhandao-v0.1.0-linux-x86_64.tar.gz`，内含：

| 目录 / 文件 | 说明 |
| :--- | :--- |
| `bin/game-server` | 纯 Rust 权威服务端（RFC6455 二进制 WS + SQLite WAL + HTTP/WASM 静态托管 + Admin API） |
| `bin/game-client` | 纯 Rust 原生客户端（零巨图程序化资产 + 联机登录/漫游/AOI） |
| `bin/xianmeng-cli` | OpenCoder Agent 完备单行 JSON CLI 与 Playbook Runner |
| `bin/agent-fleet` | 千人无头协程池与生态压测器 |
| `bin/sim-bench` | 战斗平衡与 10 期经济蒙特卡洛模拟器 |
| `server.toml` | 服务端主配置模板 |
| `web-client/` | 浏览器 WASM 包（`game_client.wasm` < 3 MB gzip + `blueprints.bundle.json.gz` < 100 KB gzip + `index.html` + `audio_worker.js`） |
| `assets/` | 130 份纯文本 YAML/JSON 程序化资产蓝图（零巨图/零 WAV） |
| `game-data/` | 数值配置表参考副本（已编译内嵌于服务端/客户端二进制，防篡改） |
| `skills/xianmeng-player/` | OpenCoder Agent Loop 战略决策 Skill 与 6 套人设模板 |
| `start-server.sh` | 一键开服脚本 |
| `SHA256SUMS.txt` | 核心二进制与静态资产完整性校验清单 |

---

## 2. 5 分钟极速部署（全新目录解压 → 局域网双端联机 + 浏览器即玩）

### 2.1 解压并校验配置

```bash
mkdir -p /opt/xianmeng && cd /opt/xianmeng
tar -xzf /path/to/xianmeng-zhandao-v0.1.0-linux-x86_64.tar.gz
cd xianmeng-zhandao-v0.1.0-linux-x86_64

# 校验二进制完整性和配置红线
sha256sum -c SHA256SUMS.txt
./bin/game-server check-config --config server.toml
```

### 2.2 启动权威服务端（自带 WASM 浏览器托管）

```bash
./start-server.sh
# 或显式指定覆盖参数：
# ./bin/game-server serve --config server.toml --bind 0.0.0.0:8080
```

启动成功后控制台会输出：
- **WebSocket 游戏入口**：`ws://<LAN_IP>:8080/ws`
- **浏览器 WASM 入口**：`http://<LAN_IP>:8080/`（局域网/公网任意现代浏览器打开 URL 即玩，零安装、首屏秒开）
- **健康探针**：`http://<LAN_IP>:8080/health`
- **全服经济监控**：`http://<LAN_IP>:8080/metrics`
- **全服领地荣誉榜**：`http://<LAN_IP>:8080/honors`

### 2.3 启动双 Native 客户端完成局域网联机

在两台局域网机器（或本机两个终端）分别运行：

```bash
# 客户端 1（天剑阁）
./bin/game-client --server <LAN_IP>:8080 --user player1 --name 凌云剑侠 --class tianjian --map M01

# 客户端 2（灵虚宫）
./bin/game-client --server <LAN_IP>:8080 --user player2 --name 青冥道子 --class lingxu --map M01
```

两客户端在 `M01`（天京仙城）自动同步实时 AOI 视野，可使用 `move 20 20`、`map M06`、`market`、`ping` 等指令实时互动；自动化烟测可追加 `--smoke --smoke-secs 2`。

---

## 3. `server.toml` 核心配置说明

| 配置节 | 配置项 | 默认值 | 说明 |
| :--- | :--- | :--- | :--- |
| `[network]` | `bind_addr` | `"0.0.0.0:8080"` | 监听网卡与端口 |
| `[network]` | `reconnect_grace_secs` | `120` | 断线重连宽限期（秒），保留活跃战斗恢复能力 |
| `[network]` | `rate_limit_burst` / `rate_limit_per_sec` | `60.0` / `40.0` | 单连接令牌桶限流参数 |
| `[storage]` | `db_path` | `"data/xianmeng.sqlite"` | SQLite WAL 持久化库路径（`:memory:` 为纯内存演示） |
| `[storage]` | `backup_dir` | `"backups"` | 热备份快照落盘目录 |
| `[hosting]` | `web_root` / `assets_root` | `"web-client"` / `"assets"` | WASM 静态站点与 `/assets/*` 蓝图目录 |
| `[guild_war]` | `schedule_cron` | `"0 20 * * 6"` | 帮战周期调度规范（每周六 20:00） |
| `[guild_war]` | `allow_manual_admin_trigger` | `true` | 是否开启 `/admin/*` 运维 HTTP 接口 |
| `[guild_war]` | `admin_token` | `"xianmeng-local-admin"` | `X-Admin-Token` 鉴权密钥（公网务必替换强随机串） |
| `[logging]` | `level` | `"info"` | 日志级别（`error`/`warn`/`info`/`debug`/`trace`） |
| `[auth]` | `allow_auto_register_on_login` | `true` | 局域网免注册自动建号开关（公网建议 `false`） |

---

## 4. 运维管理接口：手动触发帮战全阶段（测试 / 演示 / 应急）

当 `allow_manual_admin_trigger = true` 时，运维可通过 HTTP Admin API 按状态机手动推进完整帮战周期，无需等待每周定时窗口：

```bash
export ADMIN_TOKEN="xianmeng-local-admin"
export API="http://127.0.0.1:8080"

# 1. 查询当前帮战周期与阶段
curl -s -H "X-Admin-Token: ${ADMIN_TOKEN}" "${API}/admin/war/status"

# 2. 开启帮战报名阶段（Idle -> Registration）
curl -s -X POST -H "X-Admin-Token: ${ADMIN_TOKEN}" "${API}/admin/war/register"

# 3. 进入备战锁阵阶段并推送倒计时提醒（Registration -> Preparation）
curl -s -X POST -H "X-Admin-Token: ${ADMIN_TOKEN}" "${API}/admin/war/prepare"

# 4. 正式开启帮战积分赛（Preparation -> ActiveBattle）
curl -s -X POST -H "X-Admin-Token: ${ADMIN_TOKEN}" "${API}/admin/war/battle"

# 5. 原子执行帮战结算（领地所有权切换 + 无玉潜能装销毁 / 太虚定灵玉顺延 + 胜利拍卖生成）
curl -s -X POST -H "X-Admin-Token: ${ADMIN_TOKEN}" "${API}/admin/war/settle"

# 6. 归位空闲态，等待下一周期（Settling -> Idle）
curl -s -X POST -H "X-Admin-Token: ${ADMIN_TOKEN}" "${API}/admin/war/idle"
```

监控与告警探针（免鉴权只读 JSON）：
```bash
curl -s "${API}/health"   # 在线连接数与会话总数
curl -s "${API}/metrics"  # 全服银两存量、A+ 挂单、潜能销毁统计、太虚定灵玉流通量
curl -s "${API}/honors"   # 5 张 PVP 地图归属帮派、主城雕像与历史 MVP 战绩
```

---

## 5. 数据库在线热备份与安全回滚指南（SQLite WAL）

`game-server` 使用 SQLite `WAL` + `synchronous=FULL` + `BEGIN IMMEDIATE` 保障交易与帮战销毁 ACID 一致性。**切勿在服内运行期间直接 `cp data/xianmeng.sqlite`**（可能丢弃 `-wal` 未落盘页），请务必使用内置的原子 `VACUUM INTO` 热备份能力：

### 5.1 方式 A：通过 HTTP API 零停服在线热备（推荐）
```bash
curl -s -X POST -H "X-Admin-Token: ${ADMIN_TOKEN}" "${API}/admin/backup"
# 返回示例：{"ok":true,"backup_path":"backups/xianmeng_backup_1765334400000.sqlite","bytes":184320}
```
可写入宿主机 crontab 每小时自动执行：
```cron
0 * * * * curl -fsS -X POST -H "X-Admin-Token: <YOUR_SECRET>" http://127.0.0.1:8080/admin/backup >> /var/log/xianmeng-backup.log 2>&1
```

### 5.2 方式 B：通过 CLI 离线/在线热备
```bash
./bin/game-server backup --config server.toml --out backups/pre_war_epoch_1.sqlite
```

### 5.3 安全回滚步骤（故障恢复 / 演练重置）
1. 优雅停止 `game-server`（发送 `SIGINT` / `SIGTERM`，等待刷盘退出）。
2. 保留现场故障库用于事后审计：
   ```bash
   mv data/xianmeng.sqlite data/xianmeng.sqlite.broken.$(date +%s)
   rm -f data/xianmeng.sqlite-wal data/xianmeng.sqlite-shm
   ```
3. 恢复目标热备快照（`VACUUM INTO` 生成单文件一致快照，无需 WAL 伴随文件）：
   ```bash
   cp backups/xianmeng_backup_1765334400000.sqlite data/xianmeng.sqlite
   ```
4. 重新启动 `./start-server.sh` 并检查 `/health` 与 `/metrics` 确认角色、领地、装备与交易状态一致。

---

## 6. 接入千人 OpenCoder Agent 生态与公网 HTTPS/WSS 建议

### 6.1 调整 Linux 文件描述符上限（支持 1,000+ 并发连接）
```bash
ulimit -n 65536
./bin/agent-fleet --mode fleet --server 127.0.0.1:8080 --agents 1000 --max-ws 1024 --llm-qps 50
```

### 6.2 Nginx 公网 WSS / HTTP2 反向代理参考片段
```nginx
server {
    listen 443 ssl http2;
    server_name xianmeng.example.com;

    location /ws {
        proxy_pass http://127.0.0.1:8080/ws;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_read_timeout 3600s;
    }

    location / {
        proxy_pass http://127.0.0.1:8080;
        gzip on;
        gzip_types application/wasm application/json application/javascript text/html;
    }

    # 禁止公网直接访问运维接口（仅允许内网/跳板机调用）
    location /admin/ {
        allow 127.0.0.1;
        deny all;
        proxy_pass http://127.0.0.1:8080;
    }
}
```
