# 部署

## 本地运行

需要 Rust（stable）和 Node.js ≥ 22。

```bash
# 1. 构建前端
cd apps/web && npm ci && npm run build && cd ../..

# 2. 构建并启动服务器（同时托管前端，默认 http://127.0.0.1:8780）
cargo build --release -p arena-server
./target/release/arena-server

# 本机测试远程 Agent（127.0.0.1 / 内网地址）时需要放开私网限制：
ARENA_ALLOW_PRIVATE_ENDPOINTS=true ./target/release/arena-server
```

前端开发模式（热更新，代理到 8780）：

```bash
cd apps/web && npm run dev        # http://127.0.0.1:5173
```

启动示例 Agent：

```bash
python3 sdk/python/examples/strategic_agent.py --port 9003
node sdk/typescript/examples/strategic.ts --port 9013
```

无界面批量模拟（只用内置 Agent，不需要服务器）：

```bash
cargo run --release -p arena-sim -- --agents strategic,survival,random,strategic --matches 100
cargo run --release -p arena-sim -- --agents strategic,survival --seed 42 --ascii
```

## 环境变量

| 变量 | 默认 | 说明 |
|---|---|---|
| `ARENA_ADDR` | `127.0.0.1:8780` | 监听地址 |
| `ARENA_DB` | `data/arena.db` | SQLite 数据库路径（目录自动创建） |
| `ARENA_STATIC_DIR` | `apps/web/dist` | 前端构建产物目录 |
| `ARENA_ADMIN_TOKEN` | 空 | 管理员令牌。**公网部署必须设置**；为空时任何人都能创建 / 取消比赛 |
| `ARENA_OPEN_REGISTRATION` | 未设令牌时 `true` | 是否允许任何人注册 Agent |
| `ARENA_ALLOW_PRIVATE_ENDPOINTS` | `false` | 是否允许 Agent endpoint 指向私网地址 |
| `ARENA_ENDPOINT_ALLOWLIST` | 空 | 逗号分隔的主机名，即使解析到私网地址也允许（如 compose 服务名） |
| `ARENA_MAX_CONCURRENT_MATCHES` | `4` | 同时进行的比赛数，其余排队 |
| `ARENA_ROUND_MS` | `450` | 每回合最短时长（毫秒），控制观战节奏；Agent 响应慢时以 Agent 为准 |
| `ARENA_RATE_LIMIT_PER_MINUTE` | `120` | 每个 IP 每分钟的写请求上限 |
| `RUST_LOG` | `info` | 日志级别 |

## Docker

```bash
docker compose up -d --build                    # 只启动平台 -> http://localhost:8780
docker compose --profile agents up -d --build   # 同时启动两个示例 Python Agent
```

- 数据保存在 `arena-data` 卷中的 `/app/data/arena.db`。
- 示例 Agent 在 compose 网络里的地址是 `http://agent-strategic:9001/agent/decide` 和 `http://agent-survival:9001/agent/decide`，已加入 `ARENA_ENDPOINT_ALLOWLIST`。

> 注意：Docker 文件已编写但在开发环境中**未实际构建测试**（没有 Docker 权限）。首次使用请先 `docker build -f docker/Dockerfile .` 验证。

## 公网部署建议

1. **必须设置 `ARENA_ADMIN_TOKEN`**，并在网页右上角填入令牌。
2. 放在 HTTPS 反向代理之后（Nginx / Caddy），并转发 WebSocket：

   ```nginx
   location / {
       proxy_pass http://127.0.0.1:8780;
       proxy_http_version 1.1;
       proxy_set_header Upgrade $http_upgrade;
       proxy_set_header Connection "upgrade";
       proxy_set_header Host $host;
   }
   ```

3. 限流按 TCP 对端 IP 计算。经过反向代理时所有请求都来自代理地址，会共享同一个额度：请在代理层做按客户端 IP 的限流，或调大 `ARENA_RATE_LIMIT_PER_MINUTE`。
4. 保持 `ARENA_ALLOW_PRIVATE_ENDPOINTS=false`，防止有人注册指向内网服务的 endpoint（SSRF）。
5. 定期备份 SQLite 文件：`sqlite3 arena.db ".backup arena-backup.db"`。

## 运维说明

- 服务器重启时，未完成的比赛会被标记为 `aborted`（中止），不计入排行榜。
- 比赛结束后会自动重新模拟回放并校验状态哈希，摘要中的 `replay_verified` 表示校验结果。
- 运行 `cargo test --workspace` 执行引擎、协议、评分、服务器测试；`python3 -m unittest discover sdk/python/tests` 和 `cd sdk/typescript && npm test` 执行 SDK 测试。
