---
title: 墨澜核心接口：工具箱、云端保存、检测更新、证书
summary: 新增 /api/tools 编解码工具（Base64/Hex/URL/HTML/JWT/Hash/AES/UUID/时间戳）、/api/storage 本地与 WebDAV/FTP 三种保存、/api/update 检测更新、/api/ca/import 导入证书，以及代理内置的 reqable.com/cert 证书下载页，全部有实跑输出。
---

# 新增接口

统一前缀 `http://127.0.0.1:9091`（`--api` 参数可改）。

## 1. 编解码工具箱 `POST /api/tools`

对齐 Reqable 的转换面板：Base64 / Hex / URL / HTML / JWT / Hash / AES / UUID / 时间戳。

```bash
# Base64 编码
curl -sS -X POST http://127.0.0.1:9091/api/tools \
  -H 'Content-Type: application/json' \
  -d '{"op":"base64","mode":"encode","text":"墨澜"}'
# {"ok":true,"text":"5aKo5r6c"}

# SHA-256
curl -sS -X POST http://127.0.0.1:9091/api/tools \
  -H 'Content-Type: application/json' \
  -d '{"op":"hash","algo":"sha256","text":"abc"}'
# {"ok":true,"algo":"sha256","hex":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}

# AES-256-CBC 加密（key/iv 都用 hex）
curl -sS -X POST http://127.0.0.1:9091/api/tools \
  -H 'Content-Type: application/json' \
  -d '{"op":"aes","mode":"encrypt","cipher":"cbc","key":"000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f","iv":"0f0e0d0c0b0a09080706050403020100","text":"secret"}'
# {"ok":true,"algo":"aes-256-cbc","base64":"07MMYBYEIy18uSCcE66HhA==","hex":"d3b30c601604232d7cb9209c13ae8784"}

# 解密（输入 base64）
curl -sS -X POST http://127.0.0.1:9091/api/tools \
  -H 'Content-Type: application/json' \
  -d '{"op":"aes","mode":"decrypt","cipher":"cbc","key":"000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f","iv":"0f0e0d0c0b0a09080706050403020100","text":"07MMYBYEIy18uSCcE66HhA==","inputBase64":true}'

# UUID
curl -sS -X POST http://127.0.0.1:9091/api/tools -d '{"op":"uuid","count":3}'

# 时间戳互转（秒/毫秒自动识别）
curl -sS -X POST http://127.0.0.1:9091/api/tools -d '{"op":"timestamp","value":1766000000}'
# {"ok":true,"seconds":1766000000,"milliseconds":1766000000000,"rfc3339":"2025-12-17T..."}

# JWT 拆解
curl -sS -X POST http://127.0.0.1:9091/api/tools -d '{"op":"jwt","text":"eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjMifQ.sig"}'
```

支持的操作：`base64` `hex` `url` `html`（mode=encode/decode）、`hash`（md5/sha1/sha256/sha512）、`aes`（cbc/ecb，128/256，PKCS7）、`uuid`、`timestamp`、`jwt`。

## 2. 保存位置 `GET/POST /api/storage`

```bash
# 看当前配置（密码显示为 ******）
curl -sS http://127.0.0.1:9091/api/storage

# 改成 WebDAV（坚果云、Nextcloud、群晖都行）
curl -sS -X POST http://127.0.0.1:9091/api/storage \
  -H 'Content-Type: application/json' \
  -d '{"kind":"webdav","url":"https://dav.jianguoyun.com/dav/molan","username":"you@example.com","password":"应用密码","path":"backup.json"}'

# 改成 FTP
curl -sS -X POST http://127.0.0.1:9091/api/storage \
  -H 'Content-Type: application/json' \
  -d '{"kind":"ftp","url":"127.0.0.1:2121","username":"user","password":"pass","path":"backup.json"}'

# 保存 / 读取
curl -sS -X POST http://127.0.0.1:9091/api/storage/save
curl -sS -X POST http://127.0.0.1:9091/api/storage/load
```

快照结构：`{app, version, savedAt, kind, rules, records}`。
`kind=local` 写到 `--data-dir` 下的 `backup.json`（实跑 6119 字节，读回导入 2 条记录）。

## 3. 检测更新 `GET /api/update`

```bash
curl -sS "http://127.0.0.1:9091/api/update?current=0.6.0"
# {"ok":true,"repo":"baiji6/Molan-Req","latest":"v0.6.0","needUpdate":false,"assets":[...]}
```

支持 `repo=` 换仓库、`api_base=` 换 API 入口（国内可填镜像）。版本比较按 `vX.Y.Z`。

## 4. 证书

```bash
# 看当前根证书
curl -sS http://127.0.0.1:9091/api/ca.pem -o molan-req-ca.pem

# 导入自己的根证书（PEM，证书+私钥放一起）
curl -sS -X POST --data-binary @my-ca.pem http://127.0.0.1:9091/api/ca/import
# {"ok":true,"saved":".../root-ca.pem","fingerprint":"AA:BB:...","note":"重启核心后生效；P12 请先用 openssl 转成 PEM"}
```

设备端拿证书不用记地址：把手机代理指到 `本机IP:9090`，浏览器访问 `https://reqable.com/cert`（或 `http://molan.cert/`），
会返回「墨澜根证书」页面 + `.pem/.crt` 下载——和 Reqable 的做法一致，区别是证书由**本地生成**（Reqable 也是每台设备各自生成，并没有公共签发服务器）。
实跑：页面顶部指纹 `DA:D6:31:A5:...:2E`，`/cert/ca.pem` 返回 631 字节 `application/x-pem-file`。

## 5. 内置运行时 `GET /api/runtimes`

```bash
curl -sS http://127.0.0.1:9091/api/runtimes
# {"node":{"source":"system","version":"v24.22.1"},"python":{"source":"system","version":"Python 3.11.2"}}
```

若安装包里带了 `runtime/node`、`runtime/python`，`source` 会变成 `bundled`。
