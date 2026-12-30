# wol

Wol 是 wake on lan 的简写，是一个轻量、简洁的 Wol 管理服务，支持检测设备是否开机成功。

## 功能特性

- 部署简单，且可私有部署。
- 默认使用 yaml 作为配置文件，易于编辑与迁移。
- 主题切换：支持浅色主题与暗黑主题。
- 占用资源少，运行速度快。
- 跨平台：可以在 Linux、macOS 和 Windows 操作系统上运行。
- 单管理员登录，免登录查看与唤醒，管理操作由后端校验权限。
- 支持 Ping、TCP 和 MAC 核验，以及地址变化后的同网段设备发现。

## 项目截图

| 截图说明     | 截图                                                    |
| ------------ | ------------------------------------------------------- |
| 浅色主题     | ![浅色主题](resources/screenshots/浅色主题.png)         |
| 深色主题     | ![深色主题](resources/screenshots/深色主题.png)         |
| 添加新设备   | ![添加新设备](resources/screenshots/添加新设备.png)     |
| 开启页面认证 | ![开启页面认证](resources/screenshots/开启页面认证.png) |
| 页面认证     | ![页面认证](resources/screenshots/页面认证.png)         |

## 安装和使用

### Docker 中使用（Linux 推荐）

推荐使用 Docker 安装方式，使用简单方便，只需运行如下命令：

```sh
docker pull ghcr.io/nashaofu/wol:latest

# 使用docker host模式
docker run -d \
  --name wol \
  --net host \
  -v /path/to/wol.yaml:/opt/wol/wol.yaml \
  ghcr.io/nashaofu/wol:latest

# 不使用docker host模式
docker run -d \
  --name wol \
  -p 3300:3300 \
  -v /path/to/wol.yaml:/opt/wol/wol.yaml \
  ghcr.io/nashaofu/wol:latest
```

然后在浏览器中访问 `http://127.0.0.1:3300` 即可使用。

如果需要自定义配置，可将项目根目录下的 `wol.example.yaml` 文件拷贝到 `/opt/wol` 目录下并重命名为 `wol.yaml`，具体配置参考配置章节，也可以修改启动命令，指定配置文件位置。

### 系统中使用(Windows/Mac 推荐)

Windows/Mac 桌面版的 docker 不支持`--net=host`,所以推荐这种使用方式。

1. 前往[release](https://github.com/nashaofu/wol/releases)页面下载`wol-xxxx.zip`，`xxxx`表示系统架构，请根据自己的情况选择
2. 解压出`wol-xxxx.zip`中的可执行文件，然后在终端中运行即可启动服务。同时也支持在启动时指定服务的端口号与配置文件。

   ```bash
   Usage: wol [OPTIONS]

   Options:
     -p, --port <PORT>      App listen port [default: 3300]
     -c, --config <CONFIG>  Config file path [default: ./wol.yaml]
     -h, --help             Print help
     -V, --version          Print version
   ```

## 配置

项目配置文件为`wol.yaml`，配置内容如下：

```yaml
# 管理员通过 --set-admin 创建，未初始化时仅允许查看和唤醒
# 设备列表
devices:
  - name: Windows # 设备名称
    mac: 00:00:00:00:00:00 # 设备 mac 地址
    ip: 192.168.1.1 # 设备 ipv4 地址
    netmask: 255.255.255.0 # 子网掩码
    port: 9 # wake on lan 唤醒端口号，一般为 9、7 或者 0
```

## 特别说明

在这个项目中，我们使用了[Wake-On-Lan（WOL）](https://en.wikipedia.org/wiki/Wake-on-LAN)技术来实现远程唤醒功能，WOL 是一种网络唤醒技术，可以让计算机在休眠或关机状态下通过局域网进行唤醒操作。

为了启用 WOL 功能，我们需要完成以下准备工作（以 Windows 为例）：

1. 进入计算机的主板 BIOS 设置并打开 Wake On Lan 选项。需要注意的是，不同品牌的主板可能有不同的设置名称，因此请参考相应品牌的主板设置指南。
2. 在设备管理器中找到电脑网卡，右键属性，在电源管理选项中勾选`允许此设备唤醒计算机`以及`只允许幻数据包唤醒计算机`
3. 在 Wol 网页中添加设备，然后配置以下内容：
   1. MAC 地址：配置为用于唤醒设备的网卡（通常为有线网卡）的 MAC 地址
   2. IP 地址：目标主机的局域网 IP 地址
   3. 子网掩码：当前网络的子网掩码，用于指定广播数据发送到哪个子网，通常可填写 255.255.255.0
   4. 端口号：WOL 唤醒接收幻包的端口，通常为 0、7、8、9

完成这些步骤后，正常情况就可以通过局域网唤醒处于休眠状态或关机状态的计算机了。其中 1、2 步可参考：https://sspai.com/post/67003

## 贡献指南

如果您想为 Wol 做出贡献，可以按照以下步骤进行：

1. 克隆项目到本地：

   ```sh
   git clone https://github.com/nashaofu/wol.git
   ```

2. 创建新分支：

   ```sh
   git checkout -b my-feature-branch
   ```

3. 启动项目：你需要安装 rust、nodejs 与 pnpm

   ```sh
   # 启动服务端项目
   cargo run
   # 启动前端项目
   cd web && pnpm i && pnpm dev
   ```

4. 修改并提交代码：

   ```sh
   git add .
   git commit -m "Add new feature"
   ```

5. 推送代码到远程仓库：

   ```sh
   git push origin my-feature-branch
   ```

6. 创建 Pull Request：在 GitHub 上创建一个新的 Pull Request 并等待审核。

## 许可证

Wol 使用 Apache 许可证，详情请参阅 [LICENSE](LICENSE) 文件。

## 设备状态检测（本分支）

目标电脑无需安装额外程序。打开页面立即检测；页面可见时每 10 秒刷新，隐藏时停止发起新检测，回到页面立即刷新。连续 3 次无响应才显示不可达，检测错误不会伪装成离线。

每台设备可选填 `detection_ports`（最多 8 个，范围 1–65535）。Ping 或任一已配置 TCP 服务连接成功即获得可达证据。检测端口与发送 WOL 魔术包的 `port` 无关；不需要为检测而额外开启服务。

Linux 同网段检测会读取路由及邻居表，将实际 MAC 与配置 MAC 核对。可达但 MAC 不同显示“地址不匹配”，不会自动修改 IP。跨网段或无法取得 MAC 时明确提示身份未核验。缓存邻居记录本身不作为在线证据。建议在路由器为设备设置 DHCP 地址保留。

点击唤醒会保留按钮可用，发送中防止重复操作；成功发送后每 3 秒检查，最长等待 2 分钟。超时仅表示尚未检测到上线，不表示魔术包未发送。最近检测在线时间仅覆盖本页面观测，不代表实际开关机时间。页面隐藏时仍按实际经过时间计算唤醒等待超时。

状态为“在线”“不可达”“检测中”“检测异常”“地址不匹配”。网络不可达不能证明电脑已关机，TCP 服务可用也不能证明所有系统功能正常。远程关机和重启需管理员登录后使用，详见下方“管理员与远程电源控制”。

地址变化补充：配置 IP 无响应时，Linux 服务会在已有的同网段邻居记录中查找相同 MAC，并通过主动探测及再次核对 MAC 确认设备。确认后可显示在线，并在状态详情中说明检测到的当前 IP；不自动修改保存的 IP。此方法不扫描整个网段，邻居记录不存在时仍可能无法发现设备，建议同时配置 DHCP 地址保留。

卡片保持固定行数，诊断详情、当前检测地址、最近检测时间及唤醒说明统一放入状态旁的信息按钮浮层。点击打开，再点一次、点击外部或按 Esc 关闭，兼顾手机触摸操作。


## 管理员与远程电源控制

查看、唤醒免登录；设备配置、关机和重启要求管理员会话。首次配置及 Windows SSH 接入步骤见 [远程控制配置](docs/power-control.md)。已有明文 auth 配置会迁移为密码哈希，新的会话有效期为 24 小时。
