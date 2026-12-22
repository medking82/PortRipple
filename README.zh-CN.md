![PortRipple。不用再来回插拔 USB。macOS、Linux、Windows 互相共享设备。](docs/guide/zh-CN/hero.webp)

# PortRipple

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [MIT](LICENSE)

同时使用 macOS、Linux 和 Windows 时，常要把同一个安全密钥或 U 盘在几台电脑之间换来换去。这样很麻烦，反复插拔也会磨损接口。有了 PortRipple，设备插着不动，其他电脑通过局域网就能使用。

**[下载 PortRipple](https://github.com/medking82/PortRipple/releases/latest)**

## 每台都能共享，也能使用

所有电脑都用同一个应用，不分固定的主机。一台电脑可以共享自己的设备，同时使用其他电脑的设备。下图的 Mac 把安全密钥共享给 Linux 电脑，也在使用那台电脑的磁盘。

![Mac 共享安全密钥并使用磁盘，Linux 电脑共享磁盘并使用安全密钥](docs/guide/zh-CN/both.svg)

「首页」同时显示两边：这台电脑共享了什么，又在使用其他电脑的什么。

![首页左侧是三个共享项目，右侧是正在使用的安全密钥和文件夹](docs/guide/zh-CN/home.webp)

## 用插在另一台电脑上的安全密钥登录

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

**2. 配对另一台电脑。** 在「配对电脑」选择共享项目，点击「生成配对码」。在另一台电脑点击「连接其他电脑」，输入这个短码。配对码只能使用一次，10 分钟后失效。共享的电脑需要开启 SSH 服务：macOS 打开「远程登录」，Linux 安装 openssh-server，Windows 在「设置 → 系统 → 可选功能」添加「OpenSSH 服务器」并启动服务。由 Windows 共享并用短码配对，需要 0.4.3。

![配对电脑页面显示的配对码](docs/guide/zh-CN/pair.webp)

**3. 开始使用。** 配对成功后会直接打开。之后可以在「其他电脑」找到它。文件夹可以选择「浏览」或「挂载」。

![在其他电脑中查看共享文件夹的文件](docs/guide/zh-CN/open.webp)

「已共享」会列出这台电脑提供的所有项目，也可以在这里暂停文件夹。点这里或首页上的垃圾桶图标，确认后即可移除共享。「来自其他电脑」一栏的垃圾桶图标，用来移除这台电脑上的连接。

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

## 桌面应用

打开 PortRipple，或运行 `portripple gui [DIR]`。新安装的配置放在 `~/.portripple`，已有的配置会自动识别。SSH 强制命令里请继续使用原来的配置路径。macOS 上可用 `portripple native DIR` 打开旧版中文 AppKit 控制台。只需要命令行时，用 `--no-default-features` 编译。

界面支持 16 种语言：简体中文、繁体中文、英语、日语、韩语、西班牙语、法语、德语、葡萄牙语、俄语、意大利语、印尼语、越南语、泰语、土耳其语和印地语。中文和日文按所选语言使用各自的字形。暂不支持阿拉伯文等从右到左的文字。

在「外观」中可以切换「内置光影」和「桌面背景」，选择「磨砂玻璃」或「液态玻璃」，并调整不透明度。macOS 使用系统窗口模糊和可用的原生液态玻璃，Windows 使用 Acrylic，Ubuntu 的「桌面背景」只显示壁纸。

Ubuntu 上选择「实时背景」可以透出后面的窗口。实时磨砂和液态效果需要启用 Blur my Shell（已测试第 78 版）。只有在它的应用规则未使用且为默认值时，PortRipple 才会写入只针对自己的规则，切回其他背景后会还原。扩展不可用或已有其他规则时，只启用透明效果。应用不需要录屏权限。内嵌的中日韩字体子集使用 [SIL OFL](src/desktop/fonts/OFL.txt) 授权。

## 安装与更新

[下载页](https://github.com/medking82/PortRipple/releases/latest)提供 Apple 芯片 Mac、Ubuntu 26.04 x64 和 Windows x64 版本。Ubuntu 可以下载 AppImage，加上执行权限后启动。AppImage 需要 FUSE，不会安装驱动。

```sh
chmod +x PortRipple-x86_64.AppImage
./PortRipple-x86_64.AppImage
```

关闭窗口会最小化。要退出，请选择「外观 → 退出应用」。

PortRipple 启动时和之后每天会向 GitHub 检查新版本，侧栏出现蓝色版本号表示可以更新。点选之前不会下载，也可以在「外观」关闭检查。Windows 安装版和 AppImage 会原地更新，macOS 和 `.deb` 会打开系统安装器。更新前会先验证更新清单的 Ed25519 签名，再核对安装包的 SHA-256。

更新后请重启 PortRipple。独立运行的后台客户端，等空闲时再重启。0.1.0 需要手动升级一次。安装包没有发行者签名。

## 编译

需要 Rust 稳定版 1.95 或以上。在要运行的系统上编译。

```sh
cargo test --locked
cargo build --release --locked
```

把 `target/release/portripple`（Windows 为 `portripple.exe`）放到可信的程序目录。不带参数运行会管理 `~/.portripple`，也可以用 `portripple gui /absolute/private/directory` 指定目录。在 Mac 上打包应用：

```sh
mkdir -p PortRipple.app/Contents/MacOS PortRipple.app/Contents/Resources
cp LICENSE src/desktop/fonts/OFL.txt PortRipple.app/Contents/Resources/
cp deploy/Info.plist PortRipple.app/Contents/
cp target/release/portripple PortRipple.app/Contents/MacOS/
codesign --force --sign - PortRipple.app
```

## 在共享端选择设备

为专用服务账号建立一个只有它能访问的目录，同一台设备的所有客户端共用这个目录。Windows 请使用绝对路径，并把权限限制为所有者。示例中的 ID 和端口请换成你电脑上的值，只执行需要的行。

```sh
D="$HOME/.portripple"
mkdir -p -m 700 "$D"
portripple devices
portripple share "$D" key fido 1050 0406
portripple share "$D" printer ipp 8631
portripple exports 3240
portripple share "$D" scanner usbip 3240 1-2
portripple shares "$D"
```

共享名称为 1 到 48 个小写英文字母、数字或连字符。已有的名称不会被覆盖。只有配置而没有 SSH 配对时，其他电脑无法访问。

## 配对

两台电脑都是 0.4.0 或以上时，应用和命令行都可以用短码配对。由 Windows 共享时，Windows 需要 0.4.3；如果 Windows 账号名含空格或非英文字母，另一台也需要 0.4.3：

```sh
portripple pair invite printer                       # on the computer that shares
portripple pair join me@192.168.1.20/K7QF-29XM-4TRA  # on the computer that uses it
```

短码包含地址和 60 位随机数。两台电脑用它生成一把临时 SSH 密钥，OpenSSH 只允许这把密钥做一件事：交换长期使用的公钥和共享名称。回复中带有 SSH 主机密钥的证明，所以局域网里的其他机器无法冒充共享的电脑。短码只能使用一次，10 分钟后失效。在此期间拿到短码的人都能配对这一项共享，请不要公开。

共享的电脑会在 `~/.ssh/authorized_keys` 增加一行受限的公钥。另一台会在 `~/.ssh/portripple` 存放密钥、固定的主机密钥和 `printer-studio` 这样的别名，并在 `~/.ssh/config` 增加一行 `Include`。要停止某台电脑的访问，删除它对应的那一行即可。

如果 Windows 账号是管理员，OpenSSH 读取的是 `C:\ProgramData\ssh\administrators_authorized_keys`。生成配对码时 Windows 会请求授权，配对电脑触发的命令也会以管理员权限运行。用标准账号共享可以避免这两点。SSH 服务须使用默认的 shell `cmd.exe`。

### 手动配对

使用一个没有管理权限的专用账号，每台客户端的每项共享各用一把密钥，并先核对主机指纹。在服务账号的 `authorized_keys` 中，把每把公钥限制为一条固定命令，路径和公钥换成你自己的。不要开放 shell、转发或配置目录。接上设备前，先确认 OpenSSH 确实执行了限制。

```text
restrict,command="/usr/local/bin/portripple serve /home/share/.portripple printer" ssh-ed25519 REPLACE_WITH_CLIENT_PUBLIC_KEY
```

每多一台电脑，就用它自己的密钥另加一行。共享其他设备时，把 `printer` 换成对应的共享名称。然后在客户端的 SSH 配置中设置别名，并自行写入 `known_hosts`。

```text
Host lab-printer
    HostName printer-host.local
    User share
    IdentityFile ~/.ssh/lab-printer
    IdentitiesOnly yes
```

不要设置 `RemoteCommand`，也不要让登录脚本向标准输出打印内容。客户端要求免交互认证和严格的主机密钥检查。按 Ctrl+C 停止客户端。`portripple unshare "$D" printer` 会拒绝之后的连接。要立即撤销访问，还要删除对应的 SSH 公钥并结束已有会话。重新使用旧的共享名称时，留在 `authorized_keys` 里的旧公钥会恢复访问。

### 打印机

请为单台打印机准备专用的本机 IPP 服务，例如已经通过本机打印队列共享的 USB 打印机。授权范围是**整个端口**，包括其他队列和管理页面，不要开放不受限的打印服务器。

运行 `portripple client lab-printer 18631`，再用实际的队列路径添加打印机，例如 `ipp://127.0.0.1:18631/ipp/print`。多台客户端可以使用同一个队列，每个本机端口最多 16 个连接。

### 安全密钥

使用共享的密钥需要小端序 Linux，systemd 支持 OpenFile，并且有 UHID（设备号 10:239）。

1. 把程序安装到 `/usr/local/bin/portripple`，并加载 `uhid` 模块。
2. 把 `deploy` 中的两个 systemd 单元复制到 `/etc/systemd/system`，在 socket 单元中把 `SocketUser` 设为可信的桌面用户。默认只允许 root。
3. 以管理员身份运行 `systemctl daemon-reload` 和 `systemctl enable --now portripple-fido.socket`。`/dev/uhid` 保持受限。
4. 以桌面用户运行 `portripple key lab-key`，其中 `lab-key` 是配对到密钥共享的别名。

卸载前先停止并禁用这个 socket。

多台客户端可以同时待机。共享端用锁逐个处理请求，忙碌时返回 `CHANNEL_BUSY`。一次登录验证在两次响应之间最多占用 30 秒，输入 PIN 会分成多次操作，请不要同时登录，否则密钥可能让另一台的操作失效。PIN 检查不会自动重试。触摸会批准当前正在等待的请求，只在你认得这个请求时才触摸。

集成其他程序时，`portripple key-stdio lab-key` 通过标准输入输出交换 64 字节的 CTAPHID 数据，不会创建浏览器可见的设备。

### 其他 USB 设备

先用隔离且兼容的 [USB/IP 1.1.1 后端](https://docs.kernel.org/usb/usbip_protocol.html)导出设备，只监听本机回环地址，或阻止网络直接访问。在客户端运行 `portripple client lab-scanner 13240`，再用支持该端口的导入工具。Linux 加载 `vhci_hcd` 后的示例：

```sh
usbip --tcp-port 13240 list -r 127.0.0.1
sudo usbip --tcp-port 13240 attach -r 127.0.0.1 -b 1-2
usbip port
```

停止隧道前，先用导入工具断开对应的虚拟端口。一台设备同时只能由一台客户端使用。共享端只允许列出和导入已授权的总线 ID，并核对包括设备号在内的 USB/IP 描述信息，信息变化后需要重新授权。换成完全相同的设备时，不一定能分辨出来。PortRipple 不附带驱动或内核模块，也不会自动从主机上分离设备。

## 验证

运行 `cargo clippy --locked --all-targets -- -D warnings` 和 `cargo test --locked`。下面的可选测试需要一把空闲的实体密钥，只发送 INIT 和 GetInfo，并在第一个会话保持连接时打开第二个会话。

```sh
PORTRIPPLE_TEST_VID=1050 PORTRIPPLE_TEST_PID=0406 cargo test --locked --test discovery -- --ignored
```

本机检查包括 macOS 和 Ubuntu 编译、一把接在 Mac 上的实体密钥、两个经 SSH 并发的 IPP 属性查询，以及 USB/IP 协议测试数据。实际打印、实体设备的 USB/IP 导入，以及用这个独立版本完成的浏览器登录，仍需在真实硬件上验证。这个独立项目不包含私人部署脚本、账号设置或第三方 USB 服务程序。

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

在 Windows 上，JSON 输出只含 ASCII，其他输出跟随控制台代码页。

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
portripple storage unmount drop
portripple storage put drop report.pdf ./report.pdf
portripple storage get drop report.pdf ./copy.pdf
```

整盘只读和可写目录分别使用独立的别名。可写目录只允许新建文件和文件夹。需要重命名或替换原文件的应用可能无法保存。Windows 服务器的文件系统需支持硬链接才能接收上传。

### 在文件管理器中挂载网络卷

macOS 访达使用 `mount_webdav`。Ubuntu 的 GNOME 文件管理器需要 `gio` 和 GVfs DAV 后端。Windows 文件资源管理器需要启用 WebClient 服务并留出可用盘符，此功能仍在试验中。

文件夹列表缓存 2 秒，大文件按每段最多 8 MB 读取。分段读取需要两台电脑都是 0.3.6 或以上。文件名以 Unicode 传输，不受 Windows 代码页影响。Linux 上不是 Unicode 的文件名（例如旧的 GBK 或 Shift-JIS 名称）会计入 PortRipple 显示的数量，但无法打开。

读写卷只允许复制新的非空文件。空文件请通过应用内上传。不能原位编辑、覆盖或删除已有文件。请在核对传输结果后再处理源文件。

WebDAV 只在客户端本机运行，文件经 SSH 在局域网内传输。用完后在文件管理器中推出网络卷或断开网络驱动器。在 macOS 上，挂载过的共享会在下次登录和进程崩溃后自动恢复；服务器离线时会等它上线。在访达中推出只停到下次登录，`portripple storage unmount 别名` 才会彻底停止。

### 在 Linux 服务器上重新插入 U 盘

新建共享时，PortRipple 会为可识别的 USB 存储设备记录指纹。已有共享需先确认实物，趁两个共享都可访问时，在 Linux 服务器上执行以下命令。

```sh
portripple storage remember archive
portripple storage remember drop
```

将同一块盘重新挂载到原路径后，PortRipple 会核对 USB 序列号、文件系统 UUID 和目录身份，匹配后沿用原权限。若缺少标识或核对失败，请先确认设备，再重建受影响的共享。已暂停的共享保持暂停。必要时在客户端重新挂载网络卷。
