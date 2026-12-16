# 重写 / Mock / 拦截规则（第二层）

Reqable 桌面端「重写」面板的最小等价物：按 URL 正则 + 方法命中，对请求或响应改头、改 body、改状态码，或直接本地返回。

## 用法

```bash
# 热更新规则（完整替换内存中的规则集）
curl -sS -X POST --data-binary @docs/rules.example.json http://127.0.0.1:9091/api/rules
# {"ok":true,"rules":4}

# 查看当前规则
curl -sS http://127.0.0.1:9091/api/rules | python3 -m json.tool | head
```

规则文件放在 `core/data/rules.json`，启动时自动加载。

## 字段

| 字段 | 说明 |
| --- | --- |
| `url` | 必填，对完整 URL 的正则（Rust `regex`） |
| `method` | 可选，只匹配该方法 |
| `enabled` | 默认 true |
| `action.type` | `mock` / `block` / `request_header` / `response_header` / `request_body` / `response_body` |

动作参数：`mock` 用 `status`/`content_type`/`body`（不连上游）；`block` 用 `status`（默认 403）；`*_header` 用 `name`/`value`；`*_body` 用 `find`（正则）/`replace`。

## 实跑验证

```bash
$ curl -sS --proxy http://127.0.0.1:9190 --cacert core/data_test/root-ca.pem https://api.test/v1/user -w '\nstatus=%{http_code}\n'
{"mocked":true}
status=201

$ curl -s http://127.0.0.1:9191/api/records
1 POST https://postman-echo.com/post 200 OK
2 GET https://api.test/v1/user 201 Mocked by mock-user
```

命中 Mock 时 `reason` 记为 `Mocked by <规则名>`，拦截记为 `Blocked by <规则名>`，客户端列表里一眼能看出这条没走网络。
