# 管理员与 Windows 电源控制

## 当前行为

- 查看设备、检测状态、唤醒免登录。匿名唤醒仅接受已保存设备的 MAC，不能指定任意目标地址。
- 修改设备、登录设置、关机、重启以及全部电源接口（`POST /api/device/power`、`POST /api/device/power/cancel`、`GET /api/device/power/status`、`POST /api/device/power/test`）均由后端校验管理员权限，未登录返回 `401`。前端菜单判断仅用于交互。
- 无公开注册。首次管理员创建、忘记密码重置通过服务器终端完成。
- 登录 Cookie 为 HttpOnly、SameSite=Strict，有效期 24 小时；退出或改密码使全部会话失效。服务重启后需要重新登录。
- 管理操作需要会话及 CSRF 令牌（`POST` 写操作同时校验同源）。密码以 Argon2id 哈希保存，API 不返回密码或哈希；匿名设备接口不返回 SSH 用户和文件路径。

## 初始化或重置管理员

在树莓派终端以运行 WOL 服务的 pi 用户执行：

```sh
/home/pi/wol-web/wol --config /home/pi/wol-web/wol.yaml --set-admin admin
sudo systemctl restart wol-web
```

终端会隐藏输入并要求确认密码（至少 8 个字符）。不要把密码放进命令行参数、聊天或 Git。此命令也用于重置账号；重启服务后生效。管理员未初始化时，查看及唤醒继续可用，全部管理写操作拒绝执行。

旧 `auth: {username, password}` 会迁移为 `admin: {username, password_hash}`，不再要求打开整个网页就认证。启用 HTTPS 时 Cookie 自动带 Secure；当前 HTTP 服务只能通过受信任网络使用，可后续配置 HTTPS 入口。

## SSH 接入（需要在电脑侧完成后验证）

目前仅支持 Windows 正常关机和重启。每台电脑配置自己的现有 Windows 用户、SSH 端口及服务器上的密钥文件路径；网页不接收私钥内容或 Windows 密码。

1. 在目标 Windows 上启用 OpenSSH Server、启动 sshd，并确认防火墙允许树莓派连接。
2. 在树莓派生成项目专用密钥；按 Windows 账户类型安装公钥。管理员账户通常使用 `C:\ProgramData\ssh\administrators_authorized_keys`，需要正确 ACL；普通账户位置不同。
3. 从目标电脑本地读取 SSH 主机公钥指纹，通过可信渠道核对树莓派看到的主机公钥，然后保存到专用 known_hosts 文件。不自动接受首次指纹。
4. known_hosts 采用稳定设备别名：`wol-` 加 MAC 的小写十六进制（去掉冒号）。例如 `30:9C:23:01:32:13` 对应 `wol-309c23013213`。记录格式是 `别名 公钥类型 公钥内容`。
5. 在登录后的设备编辑窗口填入 SSH 用户名、端口、私钥绝对路径、known_hosts 绝对路径并保存。路径可先保存，实际操作前会检查文件是否存在。
6. 在设备编辑窗口点击连接测试，调用只读接口 `POST /api/device/power/test`：服务端仅读取已保存设备的 SSH 配置，使用相同严格选项核验设备在线与 MAC 身份后执行只读 `whoami`，仅当返回非空白身份输出时判定成功。

### 受限 `authorized_keys` 包装脚本（建议）

为收窄专用私钥的权限边界，建议在目标 Windows 的 `authorized_keys` / `administrators_authorized_keys` 中为该公钥添加限制选项（如禁用转发与伪终端 `restrict` / `no-pty` 等，具体按 OpenSSH 版本支持情况核对），并通过 `command="..."` 强制指向一个只读、受 ACL 保护的本地包装脚本。该脚本只读取 `SSH_ORIGINAL_COMMAND` 并严格白名单放行以下三条固定命令，其余一律拒绝并返回非零退出码：

- `whoami`
- `shutdown.exe /s /t 0`
- `shutdown.exe /r /t 0`

示例思路（Windows PowerShell 包装脚本需配合正确的 `authorized_keys` 调用方式并在实机上用 `POST /api/device/power/test` 验证）：

```powershell
switch ($env:SSH_ORIGINAL_COMMAND) {
  'whoami'              { whoami }
  'shutdown.exe /s /t 0' { shutdown.exe /s /t 0 }
  'shutdown.exe /r /t 0' { shutdown.exe /r /t 0 }
  default               { [Console]::Error.WriteLine('denied'); exit 1 }
}
```

专用私钥、包装脚本和配置文件只授予必要用户访问权限，不提交 Git。OpenSSH 接入参考：[微软密钥认证文档](https://learn.microsoft.com/en-us/windows-server/administration/openssh/openssh_keymanagement)。Microsoft Entra ID 账户的密钥登录限制需另行核对，不能假设所有账户类型都兼容。

## 电源操作约束与接口

服务端仅选择已保存设备，操作前重新探测并核验 MAC，不能通过客户端传入 IP 或任意命令。SSH 使用严格主机指纹校验、专用 identity/known_hosts、无交互认证。

固定命令如下：

```text
shutdown.exe /s /t 0
shutdown.exe /r /t 0
```

不提供 `/f`。Windows 在倒计时大于零时会隐含强制关闭，因此也不提供大于零的倒计时。[微软 shutdown 文档](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/shutdown/)

### 服务端倒计时、立即执行与跨页面取消

- `POST /api/device/power` 要求 `confirmed: true`，`delay_seconds` 仅允许 `0`（立即执行）或 `30`（默认 30 秒倒计时），并拒绝未知字段。
- 倒计时和任务派发均由服务端持有；前端只根据服务端返回的 `remaining_seconds` 做本地插值倒数显示，绝不在浏览器端到期时自行发起电源请求。
- 关闭或刷新网页不会停止已开始的服务端倒计时或状态跟踪；重新打开网页并登录后会从服务端恢复当前倒计时、活跃操作与历史记录。
- 倒计时（`pending`）期间可在任意已登录设备页面通过 `POST /api/device/power/cancel`（携带 `{ mac, id }`）取消。取消与倒计时到期竞争同一把锁，旧计时器无法影响后续新创建的请求。

### 状态查询、历史持久化与重启不重放

- `GET /api/device/power/status?mac=<MAC>` 返回该设备的 `remaining_seconds` 和最近 30 条操作历史（`history`，响应头 `Cache-Control: no-store`）。
- 历史持久化到与配置文件同目录的 `<config_stem>.power-history.yaml`（如 `wol.power-history.yaml`）。落盘使用同目录临时文件 `*.yaml.tmp`，在 Unix 平台设置 `0o600` 权限，写入并 `sync_all()` 后原子 `rename` 替换。
- 若历史文件存在但 YAML 解析失败，服务不会静默丢弃覆盖，而是尽量将原文件备份为 `<filename>.corrupt` 并记录错误/警告日志后再以空状态启动。
- **服务重启不重放**：启动时加载历史仅用于展示，绝不重新派发旧请求。未完成的 `pending` 会转换为 `canceled`（“服务已重启，倒计时已取消”），`sending` / `tracking` 会转换为 `unknown`（“服务已重启，执行结果未确认”）。

### 忙碌保护、冷却与保守跟踪策略

- **保守跟踪（防重放）**：SSH 返回成功只表示命令已接受，不代表电脑已完成操作；而 Windows 执行 `shutdown.exe /r /t 0` 时可能直接断开 SSH 连接导致非零返回或超时，因此只要已进入派发阶段，SSH 返回非 0 或超时也同样进入 `tracking` 观察且绝不自动重试。
- 服务端在派发后最多跟踪 180 秒：关机需检测到连续 3 次不可达才标记 `offline`；重启需先观察到连续 3 次不可达，再观察到同一台设备恢复在线且 MAC 核验通过才标记 `restarted`。超时未观察到完整过程则标记 `unknown`。
- **冷却限制**：同一设备在命令发出后 180 秒内（以及 `pending` / `sending` / `tracking` 期间）拒绝新的电源操作请求（`429 Too Many Requests`），防止不确定结果下重复执行。
- **编辑互斥**：当设备处于 `pending` / `sending` / `tracking` 活跃电源操作中时，`POST /api/device/save` 会拒绝删除该设备或修改其关键配置（如 `mac`、`ip`、`netmask`、`port`、`detection_ports`、`ssh`）并返回 `409 Conflict`；不影响其他空闲设备的编辑。

未配置 SSH、密钥缺失、身份不匹配或指纹未核验的设备不会执行电源命令。两台真实 Windows 设备的启用及电源行为测试应在用户配合、保存工作后进行；接口单元测试通过不能替代实机验证。
