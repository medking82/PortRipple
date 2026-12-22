![PortRipple。不用再来回插拔 USB。macOS、Linux、Windows 互相共享设备。](docs/guide/zh-CN/hero.webp)

# PortRipple

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [MIT](LICENSE)

同时使用 macOS、Linux 和 Windows 时，常要把同一个安全密钥或 U 盘在几台电脑之间换来换去。这样很麻烦，反复插拔也会磨损接口。有了 PortRipple，设备插着不动，其他电脑通过局域网就能使用。

**[下载 PortRipple](https://github.com/medking82/PortRipple/releases/latest)**

## 每台都能共享，也能使用

所有电脑都用同一个应用，不分固定的主机。一台电脑可以共享自己的设备，同时使用别台的设备。下图的 Mac 把安全密钥共享给 Linux 电脑，也在使用那台电脑的磁盘。

![Mac 共享安全密钥并使用磁盘，Linux 电脑共享磁盘并使用安全密钥](docs/guide/zh-CN/both.svg)

「首页」同时显示两边：这台电脑共享了什么，又在使用别台的什么。

![首页左侧是三个共享项目，右侧是正在使用的安全密钥和文件夹](docs/guide/zh-CN/home.webp)

## 用插在别台电脑上的安全密钥登录

YubiKey 一直插在 Mac 上，Linux 的浏览器会看到一个虚拟密钥。网站要求验证时，触摸实体密钥即可。多台电脑可以同时保持连接，密钥一次处理一个请求。

![在 Linux 上登录，再触摸 Mac 上的密钥](docs/guide/zh-CN/key.svg)

## 共享磁盘，原有文件不会被动到

整个磁盘只开放读取，另外指定一个文件夹接收新文件。任何共享都不能修改或删除已有文件。文件可以在 PortRipple 里打开，也可以挂载到文件管理器。

![archive 可读取整个磁盘，drop 还能添加新文件，两者都不能修改或删除](docs/guide/zh-CN/folder.svg)

## 打印，或使用其他 USB 设备

多台电脑可以通过打印服务（IPP）共用一台打印机。扫描仪等其他 USB 设备使用 USB/IP，需要另外安装驱动，同一时间只能由一台电脑使用。

## 每台电脑只能用你允许的项目

刚安装时不共享任何设备。要共享什么由你逐项选择，每台电脑的每个共享项目都要有自己的 SSH 密钥。连接使用 OpenSSH，只走你的局域网，不经云端，也不用注册账号。

![一把 SSH 密钥只能打开一个共享项目，没有密钥就无法访问](docs/guide/zh-CN/pair.svg)

## 开始使用

**1. 选择要共享的项目。** 在接着设备的电脑上打开「添加共享」，选择打印服务、USB 设备或文件夹。安全密钥的开关在「本机设备」。

![在添加共享中选择文件夹和读写权限](docs/guide/zh-CN/add.webp)

**2. 配对另一台电脑。** 在「配对电脑」选择共享项目，点击「生成配对码」。到另一台电脑的「使用别台」输入这个短码。配对码只能使用一次，10 分钟后失效。共享的电脑需要开启 SSH 服务：macOS 打开「远程登录」，Linux 安装 openssh-server。由 Windows 共享时，需要[手动设置 SSH](README.md#pairing)（英文）。

![配对电脑页面显示的配对码](docs/guide/zh-CN/pair.webp)

**3. 开始使用。** 配对成功后会直接打开。之后可以在「其他电脑」找到它。文件夹可以选择「浏览」或「挂载」。

![在其他电脑中查看共享文件夹的文件](docs/guide/zh-CN/open.webp)

「已共享」会列出这台电脑提供的所有项目，也可以在这里暂停文件夹。点这里或首页上的垃圾桶图标，确认后即可移除共享。

![已共享页面列出两个文件夹和一台打印机](docs/guide/zh-CN/shared.webp)

## 各系统支持的功能

|  | macOS | Linux | Windows |
| --- | --- | --- | --- |
| 共享和使用打印机 | 支持 | 支持 | 支持 |
| 共享和浏览文件夹 | 支持 | 支持 | 支持 |
| 挂载到文件管理器 | Finder | GNOME 文件 | 文件资源管理器，实验功能 |
| 共享安全密钥 | 支持，已用 YubiKey 测试 | 需要 HID 设备权限 | 尚未测试 |
| 在浏览器使用共享的密钥 | 不支持 | 支持 | 不支持 |
| 其他 USB 设备 | 需另装驱动 | 需另装驱动 | 需另装驱动 |

提供 Apple 芯片 Mac、Ubuntu 26.04 x64 和 Windows x64 版本。目前仍是早期版本，Windows 支持属于实验性质，已在实体 Windows 11 电脑上测试。

## 安装与更新

启动时和之后每天会自动检查新版本，侧栏出现蓝色版本号即表示可更新。确认前不会下载，也可在「外观」关闭自动检查。Windows 安装版和 AppImage 会原地更新，macOS 和 `.deb` 会打开系统安装器。

PortRipple 从 GitHub Releases 获取更新清单，验证 Ed25519 签名，再用 SHA-256 校验下载的安装包。

[下载](https://github.com/medking82/PortRipple/releases/latest)适用于 Apple 芯片 Mac、Ubuntu 26.04 x64 和 Windows x64 的版本。Ubuntu 可下载 PortRipple-x86_64.AppImage，运行 `chmod +x PortRipple-x86_64.AppImage` 后双击启动。需要 FUSE，不包含虚拟设备驱动。

关闭窗口会最小化。要退出控制台，请选择「外观 → 退出应用」。0.1.0 需要先手动升级一次。更新后重启应用，独立后台客户端应在空闲时重启。安装包未做发行者签名。

## 桌面应用

macOS、Ubuntu 和 Windows 使用同一套 Rust 界面。界面支持 16 种语言。默认命令为 `portripple`，新版会识别旧配置。已有 SSH 配对可继续使用。

在「外观」中切换内置光影和桌面背景，选择磨砂玻璃或液态玻璃，并调整不透明度。macOS 使用系统窗口模糊和可用的原生液态玻璃，Windows 使用 Acrylic。Ubuntu 的「桌面背景」只显示壁纸。「实时背景」可以透出窗口后方的内容。实时磨砂和液态折射需启用 Blur my Shell（已测试第 78 版）。仅当应用规则空闲且为默认设置时，PortRipple 才会设置只包含自身的白名单并选择动态效果。切回内置光影或桌面背景会还原默认规则。扩展不可用或已有其他规则时仅启用透明。应用无需录屏。无法载入时回退到内置背景。内嵌字体子集使用 [SIL OFL](src/desktop/fonts/OFL.txt) 授权。

打开 PortRipple.app，或运行 `portripple gui`。在「本机设备」打开安全密钥开关，在「已共享」查看名称或关闭共享。「＋ 打印服务」需要专用 IPP 端口。「＋ USB/IP」需要本机已有的 USB/IP 服务端口和总线 ID。开启开关只保存本地授权，仍需[配置 SSH 配对](README.md#pairing)。

## 命令行

macOS、Ubuntu 和 Windows 共用一个程序。Windows 使用 portripple.exe 和受限的绝对目录。以下示例按需执行，端口和设备 ID 应替换为本机值。

```sh
D="$HOME/.portripple"
mkdir -p -m 700 "$D"
portripple devices
portripple share "$D" key fido 1050 0406
portripple share "$D" printer ipp 8631
portripple exports 3240
portripple share "$D" scanner usbip 3240 1-2
portripple shares "$D"
portripple unshare "$D" scanner
```

每个客户端公钥限定到一个固定的 serve 命令。取消共享会拒绝新连接。要立即撤销客户端权限，还需断开已有会话、删除对应公钥。重用旧名称前检查授权。

- [安全密钥](README.md#security-keys)支持多台客户端待机，实际操作串行。网页注册和登录使用 Linux UHID。Mac 和 Windows 目前没有浏览器虚拟 FIDO 驱动。不要同时发起多次验证。
- [打印服务](README.md#printers)支持并发访问。授权范围包括端口下全部队列及管理接口，请使用专用服务。
- [其他 USB 设备](README.md#other-usb-devices)需要配套 USB/IP 后端和客户端驱动。每台设备同时只允许一台客户端独占。设备描述变化时需重新授权。
- Windows 仍在试验阶段。已在实体 Windows 11 电脑上测试。请先阅读[安全说明](SECURITY.md)。

## 多服务器调度

Mac 和 Ubuntu 可同时共享本机设备和连接远端服务。各端升级到 0.1.5 或以上后，在「其他电脑 → 新建连接」中按优先级填写最多八个已配对的 SSH 别名，用英文逗号分隔。只填写允许接收同一份数据、用途相同的设备。程序不会扫描局域网。

- 打印服务可用 `portripple client printer-a,printer-b 18631`，两端队列路径应一致。USB/IP 需使用相同总线 ID 和兼容设备，掉线后需重新挂接。
- Linux 标准 UHID 服务可用 `portripple key key-a,key-b`。已有 /run/portripple-hid.sock 的部署可用 key-auto。每个虚拟设备只运行一个转发服务。每把备用钥匙需要分别注册到目标账号。此版本的 Mac 可共享实体钥匙，不能向浏览器提供远端虚拟钥匙。
- 连接前先检查服务是否就绪，优先沿用可用节点，失败节点降低优先级 10 秒。不会在传输中途重放请求。断线后请先核对打印队列，换钥匙后确认当前设备并重新验证。不会复制凭据。

## 一台 UPS 给 Mac 和 PC 供电

两台电脑及通信所需的路由器或交换机都应有备用供电。UPS 数据线只接 Mac。受支持的设备可用 [macosx-ups](https://networkupstools.org/docs/man/macosx-ups.html) 读取，使用 [upsd](https://networkupstools.org/docs/man/upsd.conf.html) 提供状态。TCP 3493 仅向可信监控端开放。确保客户端关机前 Mac 和网络仍可用。

Windows 只查看电量可用 [WinNUT](https://github.com/nutdotnet/WinNUT-Client)。需要无人值守关机时，Windows 使用兼容的 [NUT 系统服务](https://networkupstools.org/docs/man/nut.exe.html)，Ubuntu 使用 nut-monitor。选择 netclient 模式，并设置独立的 secondary 监控账号。上线前核对设备名、读数、失联处理和关机策略。监控必须对应实际供电的 UPS，不能放入自动切换组，也不要用 USB/IP 转走 UPS。

## Rust CLI 和 MCP

使用随包提供的 `portripple`，也可直接运行 AppImage。macOS 程序在 `PortRipple.app/Contents/MacOS`，Windows 使用 `portripple.exe`。

```sh
portripple doctor --json
portripple status --json
portripple devices --json
portripple install --apply --json
portripple mcp
```

`install --apply` 为当前用户安装 CLI 和 MCP 副本。将返回的 `command` 和 `args` 填入 Agent 配置。`rollback --apply` 恢复上一个副本。Windows 请从另一份发行包执行。`update` 验证桌面版更新清单签名，`update --apply` 打开安装器或替换正在运行的 AppImage。

```sh
portripple plan configure printer ipp 631
portripple pool lab primary,backup --apply
portripple pools --json
portripple client @lab 18631
```

新增配置命令默认预览，核对后加 `--apply`。旧命令 `share` 和 `unshare` 仍立即生效。调度池只填已配对且可互换的设备别名，下次启动生效。`key-auto` 需要 Linux HID 套接字。禁止导出已挂载的磁盘。

界面支持 16 种语言，中文和日文按所选语言使用各自的字形。暂不支持阿拉伯文等从右到左的文字。文件名以 Unicode 传输，不受 Windows 代码页影响。在 Windows 上，JSON 输出只含 ASCII，其他输出跟随控制台代码页。

`mcp` 使用标准输入输出，十个 `portripple_` 工具默认只读或仅预览。仅在可信本地 Agent 上启用 `mcp --allow-write`，用户同意后才传 `confirm: true`。SSH 配对、驱动安装、PIN 输入和触摸由本机用户完成。

## 存储共享

U 盘保持挂载在服务端。在「添加共享 → 文件夹」选择目录和读写权限，点击「已共享」中的「只读」或「读写」按钮可调整权限。为各共享分别配对受限 SSH 密钥和别名，使用现有强制命令。客户端打开「其他电脑 → 新建连接 → 文件夹」。可把常用别名写入 `~/.portripple/storage-hosts`，每行一个。

```sh
portripple storage share archive ro "/media/usb"
portripple storage share drop rw "/media/usb/PortRipple"
portripple storage access drop ro
portripple storage access drop rw
portripple storage list archive
portripple storage mount archive
portripple storage mount drop
portripple storage unmount drop   # macOS
portripple storage put drop report.pdf ./report.pdf
portripple storage get drop report.pdf ./copy.pdf
```

整盘只读和可写目录分别使用独立的别名。可写目录只允许新建文件和文件夹。需要重命名或替换原文件的应用可能无法保存。Windows 服务器的文件系统需支持硬链接才能接收上传。

### 在文件管理器中挂载网络卷

macOS 访达使用 `mount_webdav`。Ubuntu 的 GNOME 文件管理器需要 `gio` 和 GVfs DAV 后端。Windows 文件资源管理器需要启用 WebClient 服务并留出可用盘符，此功能仍在试验中。

读写卷只允许复制新的非空文件。空文件请通过应用内上传。不能原位编辑、覆盖或删除已有文件。请在核对传输结果后再处理源文件。

WebDAV 只在客户端本机运行，文件经 SSH 在局域网内传输。用完后在文件管理器中推出网络卷或断开网络驱动器。在 macOS 上，挂载过的共享会在下次登录和进程崩溃后自动恢复；服务器离线时会等它上线。在访达中推出只停到下次登录，`portripple storage unmount 别名` 才会彻底停止。

### 在 Linux 服务器上重新插入 U 盘

新建共享时，PortRipple 会为可识别的 USB 存储设备记录指纹。已有共享需先确认实物，趁两个共享都可访问时，在 Linux 服务器上执行以下命令。

```sh
portripple storage remember archive
portripple storage remember drop
```

将同一块盘重新挂载到原路径后，PortRipple 会核对 USB 序列号、文件系统 UUID 和目录身份，匹配后沿用原权限。若缺少标识或核对失败，请先确认设备，再重建受影响的共享。已暂停的共享保持暂停。必要时在客户端重新挂载网络卷。
