<img src="assets/PortRipple.png" alt="PortRipple" width="88">

# PortRipple · USB 局域网共享

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

一个服务器，多个客户端。默认不开放任何设备。服务器管理员选择设备，并为每台客户端单独配置 SSH 公钥。使用 Rust 编写，采用 MIT 许可。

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
