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

## HAR 导入（离线查看别人的抓包）

```bash
curl -sS -X POST --data-binary @sample.har http://127.0.0.1:9091/api/har/import
# {"ok":true,"imported":1}
curl -s http://127.0.0.1:9091/api/records
# 1 GET https://api.import.test/ping 200 application/json
```

`log.entries[].request/response` 的 method、url、headers、postData.text、content.text 都会转成本地记录；
`content.encoding=base64` 的按 base64 原样保留（客户端解码），实跑验证过。

## 重放（把一条记录再发一次）

```bash
curl -sS -X POST "http://127.0.0.1:9091/api/replay?id=1"
# {"id":2,"ok":true,"replayed_from":1,"status":200}
```

实跑验证：抓包得到 id=1 的 `GET https://example.com/`（1220.2ms），重放后新增 id=2，`client` 字段为 `replay`，状态 200（1528.6ms）。
请求体是 base64 的（二进制上传）也能重放，内部先解码，`Content-Length` 按实际 body 重算。

## 断点（挂起请求，手动放行或中止）

规则动作写 `{"type": "breakpoint"}`，命中后请求会挂起（最长等 120 秒，超时按原样放行）。

```bash
# 查看当前挂起的请求
curl -s http://127.0.0.1:9091/api/pending
# {"pending":[{"body_len":0,"headers":[["Host","example.com"],["User-Agent","curl/7.88.1"],["Accept","*/*"]],"id":1,"method":"GET","url":"https://example.com/"}]}

# 放行
curl -s -X POST "http://127.0.0.1:9091/api/pending/resume?id=1&action=resume"
# {"id":1,"ok":true}

# 中止（返回错误码，默认 403）
curl -s -X POST "http://127.0.0.1:9091/api/pending/resume?id=1&action=abort&status=403"
```

实跑验证：请求被挂起后 `/api/pending` 里能看到 id=1 与它的头，`resume` 一发，curl 立刻拿到 `status=200`，记录列表里就是正常那条。

## WebSocket 透传

带 `Upgrade: websocket` 的请求走单独分支：握手头照抄给上游，拿到 `101` 后把响应头（和可能已经在缓冲区里的首帧）回给客户端，
然后用 `copy_bidirectional` 全双工透传。记录里能看到握手的状态和双向字节数：

```
GET http://127.0.0.1:9977/ws  101  Switching Protocols (WebSocket 透传 9B)
```

实跑：本地起了个 101 握手 + echo 的服务端，客户端经代理握手拿到 `101 Switching Protocols`，发 `ping` 收 `pong:ping`，记录正常入库。
注意：帧本身是透传的，还没有做逐帧解析（opcode / payload 拆解）。
