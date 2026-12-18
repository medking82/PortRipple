![PortRipple](docs/guide/hero.svg)

# PortRipple · USB 局域网共享

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

支持多台服务器和客户端同时工作。默认不开放任何设备。服务器管理员选择设备，并为每台客户端单独配置 SSH 公钥。使用 Rust 编写，采用 MIT 许可。

[下载 PortRipple](https://github.com/medking82/PortRipple/releases/latest)

## 连接局域网内的电脑

macOS、Linux 和 Windows 都能当服务器或客户端，也能同时承担两种角色。设备支持因平台而异，Windows 仍属实验性支持。请核对 SSH 主机指纹，并将每把客户端密钥限定到一个共享。

![连接局域网内的电脑](docs/guide/pair.svg)

<details>
<summary>选择要共享的服务</summary>

打印机使用单独的 IPP 服务端口。USB/IP 需要另装驱动，同一设备一次只允许一台客户端接管。

![选择要共享的服务](docs/guide/zh-Hans/add.png)

</details>

<details>
<summary>配对客户端</summary>

每台客户端为每个共享单独生成 SSH 密钥，确认服务器指纹后配置连接别名。

![配对客户端](docs/guide/zh-Hans/guide.png)

</details>

## 在 Ubuntu 上使用 Mac 的安全密钥

YubiKey 留在 Mac 上。Ubuntu 通过虚拟 HID 设备向浏览器提供验证，收到提示时触摸实体钥匙。

![在 Ubuntu 上使用 Mac 的安全密钥](docs/guide/auth.svg)

## 整盘只读，指定目录可写

让服务器保持挂载。用 `archive` 只读访问整盘，用 `drop` 在指定目录新建文件和文件夹。两个入口都不能覆盖或删除已有内容。

![整盘只读，指定目录可写](docs/guide/perm.svg)

<details>
<summary>在服务器上设置目录权限</summary>

选择「存储共享」，选好目录和访问权限后点击「共享目录」。第二个入口单独创建。

![在服务器上设置目录权限](docs/guide/zh-Hans/storage.png)

</details>

<details>
<summary>在客户端浏览文件</summary>

打开「远程连接 → 新建连接 → 存储共享」，输入已配对的 SSH 别名，点击「浏览」。

![在客户端浏览文件](docs/guide/zh-Hans/browse.png)

</details>

## 检查在线更新

PortRipple 从 GitHub Releases 获取更新清单，验证 Ed25519 签名，再用 SHA-256 校验下载的安装包。

![检查在线更新](docs/guide/upd.svg)

<details>
<summary>在外观页检查更新</summary>

点击「检查更新」，确认下载，安装完成后重新启动应用。

![在外观页检查更新](docs/guide/zh-Hans/appearance.png)

</details>

## 安装与更新

[下载](https://github.com/medking82/PortRipple/releases/latest)适用于 Apple 芯片 Mac、Ubuntu 26.04 x64 和 Windows x64 的版本。Ubuntu 可下载 PortRipple-x86_64.AppImage，运行 `chmod +x PortRipple-x86_64.AppImage` 后双击启动。需要 FUSE，不包含虚拟设备驱动。

关闭窗口会最小化。要退出控制台，请选择「外观 → 退出应用」。0.1.0 需要先手动升级一次。从 0.1.1 起可在「外观 → 检查更新」确认下载。程序通过系统 curl 下载，核验 Ed25519 签名和 SHA-256 后打开系统安装器，或替换可写的 AppImage。更新后重启应用，独立后台客户端应在空闲时重启。安装包未做发行者签名。

## 桌面应用

macOS、Ubuntu 和 Windows 使用同一套 Rust 界面。支持简体中文、繁体中文、英文、日文和韩文。保留原有的 `yubiswitch` 命令和配置目录，已有 SSH 配置可继续使用。

在「外观」中切换内置光影和桌面背景，选择磨砂玻璃或液态玻璃，并调整不透明度。macOS 使用系统窗口模糊和可用的原生液态玻璃，Windows 使用 Acrylic。Ubuntu 的「桌面背景」只显示壁纸。「实时背景」可以透出窗口后方的内容。实时磨砂和液态折射需启用 Blur my Shell（已测试第 78 版）。仅当应用规则空闲且为默认设置时，PortRipple 才会设置只包含自身的白名单并选择动态效果。切回内置光影或桌面背景会还原默认规则。扩展不可用或已有其他规则时仅启用透明。应用无需录屏。无法载入时回退到内置背景。内嵌字体子集使用 [SIL OFL](src/desktop/fonts/OFL.txt) 授权。

打开 PortRipple.app，或运行 `yubiswitch gui "$HOME/.yubiswitch"`。在「本机设备」打开安全密钥开关，在「已共享」查看名称或关闭共享。「＋ 打印服务」需要专用 IPP 端口。「＋ USB/IP」需要本机已有的 USB/IP 服务端口和总线 ID。开启开关只保存本地授权，仍需[配置 SSH 配对](README.md#pairing)。

## 命令行

macOS、Ubuntu 和 Windows 共用一个程序。Windows 使用 yubiswitch.exe 和受限的绝对目录。以下示例按需执行，端口和设备 ID 应替换为本机值。

```sh
D="$HOME/.yubiswitch"
mkdir -p -m 700 "$D"
yubiswitch devices
yubiswitch share "$D" key fido 1050 0406
yubiswitch share "$D" printer ipp 8631
yubiswitch exports 3240
yubiswitch share "$D" scanner usbip 3240 1-2
yubiswitch shares "$D"
yubiswitch unshare "$D" scanner
```

每个客户端公钥限定到一个固定的 serve 命令。取消共享会拒绝新连接。要立即撤销客户端权限，还需断开已有会话、删除对应公钥。重用旧名称前检查授权。

- [安全密钥](README.md#security-keys)支持多台客户端待机，实际操作串行。网页注册和登录使用 Linux UHID。Mac 和 Windows 目前没有浏览器虚拟 FIDO 驱动。不要同时发起多次验证。
- [打印服务](README.md#printers)支持并发访问。授权范围包括端口下全部队列及管理接口，请使用专用服务。
- [其他 USB 设备](README.md#other-usb-devices)需要配套 USB/IP 后端和客户端驱动。每台设备同时只允许一台客户端独占。设备描述变化时需重新授权。
- Windows 仍在试验阶段。已通过 Wine 测试，原生桌面效果仍需真机验证。请先阅读[安全说明](SECURITY.md)。

## 多服务器调度

Mac 和 Ubuntu 可同时共享本机设备和连接远端服务。各端升级到 0.1.5 或以上后，在「远程连接 → 新建连接」中按优先级填写最多八个已配对的 SSH 别名，用英文逗号分隔。只填写允许接收同一份数据、用途相同的设备。程序不会扫描局域网。

- 打印服务可用 `yubiswitch client printer-a,printer-b 18631`，两端队列路径应一致。USB/IP 需使用相同总线 ID 和兼容设备，掉线后需重新挂接。
- Linux 标准 UHID 服务可用 `yubiswitch key key-a,key-b`。已有 /run/yubiswitch-hid.sock 的部署可用 key-auto。每个虚拟设备只运行一个转发服务。每把备用钥匙需要分别注册到目标账号。此版本的 Mac 可共享实体钥匙，不能向浏览器提供远端虚拟钥匙。
- 连接前先检查服务是否就绪，优先沿用可用节点，失败节点降低优先级 10 秒。不会在传输中途重放请求。断线后请先核对打印队列，换钥匙后确认当前设备并重新验证。不会复制凭据。

## 一台 UPS 给 Mac 和 PC 供电

两台电脑及通信所需的路由器或交换机都应有备用供电。UPS 数据线只接 Mac。受支持的设备可用 [macosx-ups](https://networkupstools.org/docs/man/macosx-ups.html) 读取，使用 [upsd](https://networkupstools.org/docs/man/upsd.conf.html) 提供状态。TCP 3493 仅向可信监控端开放。确保客户端关机前 Mac 和网络仍可用。

Windows 只查看电量可用 [WinNUT](https://github.com/nutdotnet/WinNUT-Client)。需要无人值守关机时，Windows 使用兼容的 [NUT 系统服务](https://networkupstools.org/docs/man/nut.exe.html)，Ubuntu 使用 nut-monitor。选择 netclient 模式，并设置独立的 secondary 监控账号。上线前核对设备名、读数、失联处理和关机策略。监控必须对应实际供电的 UPS，不能放入自动切换组，也不要用 USB/IP 转走 UPS。

## Rust CLI 和 MCP

使用随包提供的 `yubiswitch`，也可直接运行 AppImage。macOS 程序在 `PortRipple.app/Contents/MacOS`，Windows 使用 `yubiswitch.exe`。

```sh
yubiswitch doctor --json
yubiswitch status --json
yubiswitch devices --json
yubiswitch install --apply --json
yubiswitch mcp
```

`install --apply` 为当前用户安装 CLI 和 MCP 副本。将返回的 `command` 和 `args` 填入 Agent 配置。`rollback --apply` 恢复上一个副本。Windows 请从另一份发行包执行。`update` 验证桌面版更新清单签名，`update --apply` 打开安装器或替换正在运行的 AppImage。

```sh
yubiswitch plan configure printer ipp 631
yubiswitch pool lab primary,backup --apply
yubiswitch pools --json
yubiswitch client @lab 18631
```

新增配置命令默认预览，核对后加 `--apply`。旧命令 `share` 和 `unshare` 仍立即生效。调度池只填已配对且可互换的设备别名，下次启动生效。`key-auto` 需要 Linux HID 套接字。禁止导出已挂载的磁盘。

`mcp` 使用标准输入输出，十个 `portripple_` 工具默认只读或仅预览。仅在可信本地 Agent 上启用 `mcp --allow-write`，用户同意后才传 `confirm: true`。SSH 配对、驱动安装、PIN 输入和触摸由本机用户完成。

## 存储共享

U 盘保持挂载在服务端。在「添加共享 → 存储共享」选择目录和读写权限，点击「已共享」中的 RO 或 RW 可调整权限。为各共享分别配对受限 SSH 密钥和别名，使用现有强制命令。客户端打开「远程连接 → 新建连接 → 存储共享」。可把常用别名写入 `~/.yubiswitch/storage-hosts`，每行一个。

```sh
yubiswitch storage share archive ro "/media/usb"
yubiswitch storage share drop rw "/media/usb/PortRipple"
yubiswitch storage access drop ro
yubiswitch storage access drop rw
yubiswitch storage list archive
yubiswitch storage put drop report.pdf ./report.pdf
yubiswitch storage get drop report.pdf ./copy.pdf
```

整盘只读和子目录读写使用不同别名。只允许新建，拒绝重名、链接和路径越界，不能覆盖或删除。Windows 服务端提交上传需要文件系统支持硬链接。Linux 绑定当前挂载，重启或重新挂载后需核实卷并重新创建共享。文件通过应用内浏览器访问。
