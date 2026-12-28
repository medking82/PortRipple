![PortRipple. Plug in once. Use it everywhere. It shares USB devices across macOS, Linux and Windows.](docs/guide/en/hero.webp)

# PortRipple

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [GPL-3.0](LICENSE) · [Security](SECURITY.md)

If you work on macOS, Linux and Windows, you probably move the same security key or drive from one computer to the next all day. It is a nuisance, and every move wears the ports. With PortRipple each device stays where it is and your other computers use it over the local network.

**[Download PortRipple](https://github.com/medking82/PortRipple/releases/latest)**

## Every computer can share and use

There is one app and no fixed server. A computer can share its own devices and use devices from other computers at the same time. Here the Mac shares its security key with a Linux PC and uses the drive of that PC.

![The Mac shares a security key and uses a drive. The Linux PC shares the drive and uses the security key.](docs/guide/en/both.svg)

**Home** shows both sides: what this computer shares and what it uses from others.

![Home with three shares on the left and a security key and a folder in use on the right](docs/guide/en/home.webp)

## Sign in with a security key in another computer

Leave the YubiKey in the Mac. The browser on Linux sees a virtual key. When the website asks, touch the real one. Several computers can stay connected, and the key answers one request at a time.

![Sign in on Linux, then touch the key on the Mac](docs/guide/en/key.svg)

## Share a drive and keep its files safe

Share the whole drive for reading, and one folder for new files. No share lets another computer change or delete what is already there. Open the files in PortRipple or mount them in the file manager.

![archive opens the whole drive for reading. drop also accepts new files. Neither can change or delete files.](docs/guide/en/folder.svg)

## Print, or use another USB device

Several computers can use one printer through a print service (IPP). Other USB devices, such as a scanner, work through USB/IP. That needs separate drivers, and one computer uses the device at a time. A keyboard and mouse on a Linux computer can also control several Windows computers without a driver. This is [experimental](#keyboard-and-mouse-for-several-computers).

## Each computer gets only what you allow

A new installation shares nothing. You choose each share, and each computer needs its own SSH key for each share. The connection uses OpenSSH on your own network. There is no cloud relay and no account.

![One SSH key opens one share. A computer without a key gets no access.](docs/guide/en/pair.svg)

## Get started

**1. Choose what to share.** On the computer that has the device, open **Add share**. Pick a print service, a USB device or a folder. Security keys have a switch under **Devices**.

![Add share with a folder and read and write access](docs/guide/en/add.webp)

**2. Pair the other computer.** Under **Pair computers**, choose the share and press **Create code**. Type the short code on the other computer, under **Use another computer**. The code works once and expires in 10 minutes. The sharing computer needs its SSH server on: Remote Login on macOS, openssh-server on Linux, OpenSSH Server on Windows (Settings → System → Optional features, then start the service). Sharing from Windows by code needs 0.4.3.

![A pairing code under Pair computers](docs/guide/en/pair.webp)

**3. Use it.** The share opens as soon as the code is accepted. Later, find it under **Other computers**. For a folder, choose **Browse** or **Mount**.

![Files of a shared folder in Other computers](docs/guide/en/open.webp)

**Shared** lists everything this computer offers. You can pause a folder there. The waste bin next to a share, here and on Home, removes it after a question, and can forget its paired computers too. The link **Paired** shows which computers are paired with a share. The waste bin there ends one pairing. The waste bin next to something you use from another computer removes that connection from this computer.

![Two folders and a printer under Shared](docs/guide/en/shared.webp)

### When a connection breaks

PortRipple connects again by itself and tries at most 10 seconds apart. **Home** and **Other computers** show how long a connection has been away and why. **Connect** tries at once and **Stop** ends it.

- A running copy to or from a mounted folder waits for the connection and goes on.
- A download in PortRipple goes on behind its last complete part. An upload starts again from its beginning.
- A keyboard and mouse come back when nobody has touched them for two seconds.
- A USB device is never taken back from another computer that uses it now. The connection ends and you decide.
- A paused or removed share is asked for about once a minute. If the pairing is no longer valid, the connection ends and you pair again.

Both computers need 0.5.0 or newer for all of this.

### Let an AI agent set it up

Paste this into Claude Code, Codex or another agent that can run commands on the computer:

```text
Install the latest PortRipple on this computer and set it up. Read the README first:
https://github.com/medking82/PortRipple

1. Ask me whether this computer shares a device or uses one, and which device.
2. Download the package for this system from GitHub Releases. Check it against SHA256SUMS before you install it.
3. If this computer shares, turn on its SSH server and allow the local network only.
4. Before you use sudo or administrator rights, install a driver or change system settings, tell me what you will do and wait for my answer.
5. Add PortRipple to your MCP servers (portripple mcp). Keep it read-only, without --allow-write.
6. Show me how to create the pairing code and where to enter it. Do not publish the code.
7. Check that the share works. Then list what you changed and how to undo it.
```

## What works on each system

|  | macOS | Linux | Windows |
| --- | --- | --- | --- |
| Share and use printers | Yes | Yes | Yes |
| Share and browse folders | Yes | Yes | Yes |
| Mount folders in the file manager | Finder | GNOME Files | File Explorer, experimental |
| Share a security key | Yes, tested with a YubiKey | Needs access to the HID device | Not tested |
| Use a shared key in the browser | No | Yes | No |
| Share a keyboard and mouse | No | Yes, experimental | No |
| Use a shared keyboard and mouse | No | No | Yes, experimental |
| Other USB devices | Separate drivers | Separate drivers | Separate drivers |

Downloads are for macOS on Apple silicon, Ubuntu 26.04 x64 and Windows x64. This is an early release and Windows support is experimental. The Windows build is tested on a physical Windows 11 PC.

## Desktop

Open PortRipple or run `portripple gui [DIR]`. New installations use ~/.portripple. Existing profiles are detected automatically. Keep using the existing profile path in forced SSH commands. Use `portripple native DIR` on macOS for the older Chinese AppKit console. Build with `--no-default-features` for a CLI-only installation.

The interface is available in 16 languages: Simplified and Traditional Chinese, English, Japanese, Korean, Spanish, French, German, Portuguese, Russian, Italian, Indonesian, Vietnamese, Thai, Turkish and Hindi. Chinese and Japanese text uses the character forms of the selected language. Right-to-left scripts such as Arabic are not supported yet. Appearance lets you switch between the built-in background and Desktop (the default on macOS), select frosted or liquid glass and adjust opacity. The profile stores these preferences in language and appearance.

Desktop uses Liquid Glass on macOS 26 and newer, macOS window blur on older versions and with frosted glass, Windows Acrylic, or a locally decoded GNOME wallpaper on Ubuntu (PNG, JPEG or WebP). On Ubuntu, Desktop shows only the wallpaper. Choose Appearance → Live to see windows behind PortRipple. For real-time Frosted and Liquid effects, enable Blur my Shell (tested with version 78). With unused default application rules PortRipple sets a PortRipple-only whitelist and selects a dynamic pipeline. Switch back to Desktop or Built-in to restore those defaults. If existing rules conflict or the extension is unavailable, Live uses transparency alone. No screen recording is required. Unsupported backgrounds fall back to the built-in picture. The bundled CJK font subsets are distributed under the [SIL Open Font License](src/desktop/fonts/OFL.txt).

## Computers without a desktop

On a server, run `portripple menu` in a terminal. Choose with the arrow keys and Enter, or type a number if the terminal does not support keys. The menu shares devices, pairs computers, connects and switches. It also shows the paired computers of a share and ends a pairing. It follows the system language. The Linux text console cannot show Chinese, Japanese, Korean, Thai and Hindi and uses English there.

## Installation and updates

[Downloads](https://github.com/medking82/PortRipple/releases/latest) include macOS Apple Silicon, Ubuntu 26.04 x64 and Windows x64. On Ubuntu, download PortRipple-x86_64.AppImage, run `chmod +x PortRipple-x86_64.AppImage` and launch it. The AppImage needs FUSE and does not install drivers. Closing the window quits the app. It asks first when you use a device of another computer or a transfer runs. What you share stays available. On Linux, Appearance has a switch to minimize the window instead.

On Windows, closing the window keeps PortRipple in the notification area. Its menu there opens the window or quits, and Appearance has a switch to quit on close instead. The installed app starts at sign-in without a window, which you can switch off in Appearance.

PortRipple asks GitHub for a new version when it starts and once a day. A blue version number in the sidebar means one is available. Nothing is downloaded until you select it, and Appearance has a switch to turn the check off. Windows Setup and AppImage installations update in place. The macOS package and the Ubuntu `.deb` open the system installer.

PortRipple verifies the Ed25519 signature on the GitHub Releases manifest, then checks the downloaded package against its SHA-256 hash.

The window restarts itself after an update. If it holds connections, it waits until you select the restart button, and the new window opens them again. The update from 0.4.7 does not do this yet, and connections entered by hand do not come back. A device that another computer took meanwhile stays there. A mounted folder changes to the new version by itself. If a program uses it, PortRipple asks you to eject it and mount it again. Versions before 0.4.6 need a manual restart. Restart other separate background clients when they are idle. After the update from 0.4.7, open PortRipple once on a computer that shares folders before you restart that computer. Otherwise share the folders again. Version 0.1.0 needs one manual upgrade. The packages do not have publisher signatures.

## Build

Use stable Rust 1.95 or newer. Build for the OS that will run the program.

```sh
cargo test --locked
cargo build --release --locked
```

Install target/release/portripple (portripple.exe on Windows) into a trusted executable directory. On all three platforms, run without arguments to manage ~/.portripple or use `portripple gui /absolute/private/directory`. For Alpine Linux and other servers, the releases have one static program without the desktop app (`PortRipple-Linux-musl-x64.tar.gz`). To build it:

```sh
rustup target add x86_64-unknown-linux-musl
cargo build --release --locked --no-default-features --target x86_64-unknown-linux-musl
```

To bundle the console locally on a Mac:

```sh
mkdir -p PortRipple.app/Contents/MacOS PortRipple.app/Contents/Resources
cp LICENSE src/desktop/fonts/OFL.txt PortRipple.app/Contents/Resources/
cp deploy/Info.plist PortRipple.app/Contents/
cp target/release/portripple PortRipple.app/Contents/MacOS/
codesign --force --sign - PortRipple.app
```

## Choose devices on the server

Create one private directory owned by the dedicated service account. Use the same directory for all clients of a device. On Windows use an absolute path with an owner-only ACL. Replace the example IDs and ports with the values from your machine.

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

Choose only the lines you need. The Mac console shows local hardware, switches for FIDO devices and controls to add IPP or USB/IP endpoints. A share name is 1–48 lowercase ASCII letters, digits or hyphens. A second grant cannot overwrite an existing name. The profile alone grants no network access.

## Pairing

From 0.4.0 on both computers, the app and the CLI pair with a short code. If Windows is the sharing side, it needs 0.4.3, and so does the other computer when the Windows account name has a space or non-English letters:

```sh
portripple pair invite printer                       # on the computer that shares
portripple pair join me@192.168.1.20/K7QF-29XM-4TRA  # on the computer that uses it
```

The code holds the address and 60 random bits. Both computers derive a temporary SSH key from it, and OpenSSH lets that key do one thing: exchange the lasting public key for the name of the share. The answer carries a proof over the SSH host key, so another machine on the network cannot take the place of the sharing computer. The code works once and for 10 minutes. Anyone who has it in that time can pair with this one share, so do not post it in public.

The sharing computer gets one restricted line in `~/.ssh/authorized_keys`. The other one gets a key, a pinned host key and an alias such as `printer-studio` in `~/.ssh/portripple`, and one `Include` line in `~/.ssh/config`. To see the paired computers and to end a pairing, use **Shared** or these commands on the computer that shares:

```sh
portripple pair list
portripple pair remove printer studio  # if two have this name, add the end of the key
```

This deletes the line and ends the open sessions of that share. Computers that are still paired connect again. The other computer chose its name itself, so compare the end of the key. `ssh-keygen -y -f ~/.ssh/portripple/ALIAS` shows it there.

If the Windows account is an administrator, OpenSSH reads `C:\ProgramData\ssh\administrators_authorized_keys` instead. Windows then asks for permission when you create a code, and the paired computer's command runs with administrator rights. Only a terminal opened as administrator can list or end the pairings then. The window shows the commands. Share from a standard account to avoid all this. The SSH server must use its default shell, `cmd.exe`.

### Pairing by hand

Use one dedicated, unprivileged server account, a unique client key per client and share, and a verified host fingerprint. Restrict each public key in the server account's authorized_keys to a fixed command. Replace paths and the key. Never grant a shell, forwarding, or access to the profile directory. Check that your OpenSSH server enforces the restriction before connecting hardware.

```text
restrict,command="/usr/local/bin/portripple serve /home/share/.portripple printer" ssh-ed25519 REPLACE_WITH_CLIENT_PUBLIC_KEY
```

For another computer, add a separate line with its own key. Change printer to the selected profile name for a different device. Configure an alias in the client's SSH config and provision known_hosts independently.

```text
Host lab-printer
    HostName printer-host.local
    User share
    IdentityFile ~/.ssh/lab-printer
    IdentitiesOnly yes
```

Do not configure a RemoteCommand or print messages to stdout. The client requires noninteractive authentication and strict host key checking. Stop a client with Ctrl+C. `portripple unshare "$D" printer` ends the share and its open sessions. The SSH keys stay and regain access if you reuse the share name. `portripple pair remove` deletes them.

### Printers

Use a dedicated local IPP service for a single printer, such as a USB printer already exposed through a local print queue. The grant includes the **entire port**, including other queues and management endpoints. Do not expose an unrestricted print server.

Run `portripple client lab-printer 18631`. Add the printer using its actual queue path, for example `ipp://127.0.0.1:18631/ipp/print`. Multiple clients can use the same queue. Each local listener allows up to 16 connections.

### Security keys

On a little-endian Linux client with systemd supporting OpenFile and Linux UHID at 10:239, install the binary at /usr/local/bin/portripple. Load uhid. Copy the two systemd units from deploy to /etc/systemd/system. Set SocketUser to the trusted desktop user in the socket unit. The default is root only. Run `systemctl daemon-reload` and `systemctl enable --now portripple-fido.socket` as administrator. Keep /dev/uhid restricted. Run `portripple key lab-key` as the desktop user with an alias paired to the key profile. Stop and disable the socket before uninstalling.

Idle clients can stay connected. If the key is pulled out, their session ends about a second later and they connect again by themselves. The server serializes operations using a shared lock and returns CHANNEL_BUSY for contention. An assertion sequence retains the lock for up to 30 seconds between responses. A PIN exchange spans multiple operations. Avoid simultaneous sign-ins. A key may invalidate another client's ongoing operation. There is no automatic retry of PIN checks. One wrong PIN pauses all shared keys of that computer for every client. Check the PIN there, then choose **Resume** under **Devices**, **Shared** or in the terminal menu. A restart does not end the pause. The physical touch belongs to the pending operation, so only authorize requests you recognize.

For integrations, `portripple key-stdio lab-key` exchanges binary 64-byte CTAPHID reports over stdin/stdout. It does not create a browser-visible device. It ends with an error when the key is pulled out or paused.

### Other USB devices

On Linux, `portripple usb on BUS_ID` prepares a device as described [below](#usb-receiver-on-alpine-linux-used-on-windows-11). With another backend, first export the device using an isolated, compatible [USB/IP 1.1.1 backend](https://docs.kernel.org/usb/usbip_protocol.html). Bind it to loopback or block direct network access. On the client run `portripple client lab-scanner 13240` and use an OS importer supporting that port. Example on Linux with vhci_hcd loaded:

```sh
usbip --tcp-port 13240 list -r 127.0.0.1
sudo usbip --tcp-port 13240 attach -r 127.0.0.1 -b 1-2
usbip port
```

Detach the assigned virtual port with the importer before stopping the tunnel. A device has one importer at a time. The server restricts listing and import to the approved bus ID and checks its speed, vendor, product, version and class. The device can be plugged in again at the same port. Another device of the same model there is accepted too. Shares made before this version also record the device number. Share the device again if such a share is refused. No driver or kernel module is included.

Several paired computers can take turns. Allow it on the sharing computer, then take the device from any of them. The previous computer does not take it back by itself.

```sh
portripple switching "$D" scanner on  # on the computer that shares
portripple take lab-scanner           # on the computer that wants the device
```

### Keyboard and mouse for several computers

Experimental. A Linux computer can share a keyboard, a mouse or a wireless receiver, and Windows computers use it one at a time. No USB driver is needed, because PortRipple sends key presses and movements instead of the USB device.

1. On Linux open **Devices**, choose **Share device** next to the receiver and pick **Keyboard and mouse**. Pair each Windows computer.
2. On each Windows computer choose **Use here** and accept the question.
3. Under **Shared**, choose who uses it. If you turn on **Allow switching**, you can also tap Right Ctrl or Scroll Lock twice, or hold both mouse buttons for a second, to move to the next computer. Without switching, tapping Right Ctrl or Scroll Lock twice returns them to the Linux computer.

```sh
portripple share "$HOME/.portripple" desk input 1234 5678  # Linux, IDs from "portripple devices"
portripple switching "$HOME/.portripple" desk on
portripple input desk-studio                               # Windows
```

The Linux account must be able to read `/dev/input`, as root or as a member of the `input` group. Two connected devices with the same ID are refused. Windows does not accept this input at the sign-in screen or in administrator prompts.

### USB receiver on Alpine Linux, used on Windows 11

Experimental. Tested with a virtual USB mouse on Alpine 3.25 in a virtual machine, used on a physical Windows 11 PC through usbip-win2 0.9.8.1. On a wired network a movement usually reached the pointer in about 1 ms, and took 5 ms at most with all processors busy. Wi-Fi had single delays of up to 21 ms. A physical air mouse receiver has not been tested yet, and its own radio adds to this. Use this way if the input has to work as a real USB device. Otherwise the keyboard and mouse share above needs no driver.

> **Keep TCP 3240 closed.** usbipd listens on every network address and asks for no password. If other computers reach port 3240, they get the device without PortRipple and SSH. `portripple usb on` blocks the port with nftables before it starts usbipd. If you start usbipd yourself, block the port first.

**With an AI agent.** Run the agent on the Windows 11 PC. It needs SSH access to Alpine as root. Fill in the first line:

```text
Alpine address: root@<IP address>
Share the USB receiver on that Alpine computer with this Windows 11 PC through PortRipple 0.4.5 or newer.
Follow the section "USB receiver on Alpine Linux, used on Windows 11" in https://github.com/medking82/PortRipple

1. Read only at first. On Alpine check that it is x86_64, the kernel (uname -r, "lts" is needed), whether it runs from RAM, where the boot medium is mounted and its free space, and which USB receivers there are. Show me the result and ask which one to share.
2. If VirtualHere or another USB sharing program runs, ask me before you stop it. Do not uninstall it.
3. Do not cut off the keyboard I need: the receiver stops working on Alpine while it is shared.
4. On Alpine install the packages from the README and the static program from the latest release. Check SHA256SUMS. Then run portripple usb on, share, and pair invite.
5. From Windows check that TCP port 3240 on Alpine cannot be reached. If it can, run portripple usb off for the receiver and stop.
6. On a diskless system set up lbu and the package cache as in the README, then run portripple usb keep.
7. On Windows install PortRipple. Before you install usbip-win2 0.9.8.1 or newer, ask me, create a restore point, and tell me that USB devices disconnect for a moment. Never turn on test signing.
8. Pair with the code, choose Use here, and let me test movement and every button.
9. After pairing run lbu commit again. Ask me before you restart Alpine to check that the share comes back.
10. Before each driver, firewall or system change, wait for my answer. At the end list the changes and how to undo them.
```

**On Alpine (x86_64), as root.** You need the `lts` kernel. The `virt` kernel has no USB/IP modules. Download `PortRipple-Linux-musl-x64.tar.gz` from the [latest release](https://github.com/medking82/PortRipple/releases/latest), copy the static program `portripple` in it to `/usr/local/bin/portripple`, then:

```sh
apk add openssh nftables linux-tools-usbip
rc-update add sshd
rc-service sshd start
chmod 755 /usr/local/bin/portripple
portripple
```

The menu works with the arrow keys. Choose the option to add a share, then the receiver, and pair the Windows computer with the code. **Keep sharing after a restart** saves everything. The same steps as commands:

```sh
mkdir -p -m 700 /root/.portripple
portripple usb list                    # shows the bus ID, for example 1-2
portripple usb on 1-2                  # module, firewall rule, usbipd, bind
portripple share /root/.portripple air-mouse usbip 3240 1-2
portripple pair invite air-mouse
portripple usb keep                    # after a restart and after replugging
```

`usb on` runs `modprobe usbip-host`, adds the firewall rule, starts `usbipd -D` and runs `usbip bind -b 1-2`. The receiver stops working on Alpine until `portripple usb off 1-2`. Drives and hubs are refused. Plug the receiver into the same port again and the share stays valid. A different port needs a new share. To use it on Alpine again for good, remove the share in the menu. With commands, run `portripple unshare /root/.portripple air-mouse` and then `portripple usb off 1-2`. `usb off` alone lasts until the next `usb on` or restart.

If you have your own nftables rules, allow SSH in them and add `iifname != "lo" tcp dport 3240 drop`. Reloading or stopping the nftables service deletes all rules, also the one of PortRipple. `usb keep` puts it back within about two seconds. Without `usb keep`, run `portripple usb on 1-2` again.

**On a diskless system,** the settings and the packages have to be on the boot medium. Set both up once, here for a stick that Alpine mounts at `/media/usb`:

```sh
setup-lbu usb
setup-apkcache /media/usb/cache
apk cache download
portripple usb keep
```

Without the package cache, usbip and nftables are missing after a restart and nothing is shared. `usb keep` runs these commands for you. Run `lbu commit` again after each new or ended pairing and each change:

```sh
lbu include /usr/local/bin/portripple  # the program
lbu include /root/.portripple          # shares
lbu include /root/.ssh                 # authorized_keys and pairings
lbu commit                             # also saves /etc with the SSH host keys
```

If the host keys are not saved, Alpine makes new ones and Windows refuses to connect. The saved file contains private keys without encryption.

**On Windows 11 x64:**

1. Create a restore point and install [usbip-win2](https://github.com/vadimgrn/usbip-win2/releases), 0.9.8.1 or newer. PortRipple does not include this driver. The installer restarts the USB hubs, so close files on USB drives first. Stop if it asks you to turn on test signing.
2. In PortRipple open **Pair computers**, enter the code, and choose **Use here**. The app opens the tunnel and attaches the receiver. **Stop** detaches it.

By hand, keep the first command running and use a second terminal for the others:

```sh
portripple client air-mouse-alpine 13240
```

```sh
usbip.exe -t 13240 list -r 127.0.0.1
usbip.exe -t 13240 attach -r 127.0.0.1 -b 1-2 --receive-mode low-latency --once
usbip.exe port
usbip.exe detach -p 1
```

Use the port number that `usbip.exe port` shows, and detach before you stop the tunnel. For other computers, a lost connection can block the device for some minutes.

**Reconnecting.** When you started the device with "Use here", PortRipple connects it again after the network, Alpine or the receiver was away, as described [above](#when-a-connection-breaks). A Linux client reconnects only as root, because attaching a device asks for the password. A device that you attached with the commands above is not reconnected by PortRipple.

## Validation

Run `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked`. The optional test below uses an idle physical key and sends only INIT and GetInfo. It opens a second session while the first remains connected.

```sh
PORTRIPPLE_TEST_VID=1050 PORTRIPPLE_TEST_PID=0406 cargo test --locked --test integration discovery -- --ignored
```

Local checks covered macOS and Ubuntu builds, a Mac physical key, two concurrent IPP attribute queries over SSH and USB/IP protocol fixtures. Printing paper, physical USB/IP import and end-to-end browser login through this standalone release require hardware validation. This independent project includes no private deployment scripts, account settings or third-party USB server binaries.

## Multiple servers

A Mac or Ubuntu host can serve its own grants and connect to remote services at the same time. Upgrade every endpoint to 0.1.5 or later for pools. In Other computers → New connection, enter up to eight separately paired SSH aliases in priority order, separated by commas. Use only interchangeable devices you authorize for the same data. No LAN discovery is performed.

- For a print queue, run `portripple client printer-a,printer-b 18631`. Both servers must expose the same queue path. For USB/IP use equivalent devices with the same bus ID and matching drivers. Reattach an importer after a disconnect.
- For Linux UHID, run `portripple key key-a,key-b` with the standard socket described above. The separate `key-auto` command targets an existing /run/portripple-hid.sock deployment. Run only one relay per virtual device. Each physical key must already be enrolled separately with the intended accounts. macOS can serve physical keys but has no browser virtual HID client in this build.
- The scheduler waits for a matching readiness message before forwarding data. It prefers the working endpoint and deprioritizes failed hosts for 10 seconds. Active streams stay on one host. A broken connection does not replay the last request. Check the print queue before resubmitting. For a switched key, restart authentication and verify which key is active. Credentials are never copied between keys.

## One UPS powering a Mac and PC

Connect the UPS data cable to the Mac. Supply backup power to both hosts and any required LAN equipment. For a supported UPS, use [macosx-ups](https://networkupstools.org/docs/man/macosx-ups.html) and [upsd](https://networkupstools.org/docs/man/upsd.conf.html). Limit TCP 3493 to trusted monitoring clients. Keep the server available long enough for clients to shut down.

For display only, Windows users can use [WinNUT](https://github.com/nutdotnet/WinNUT-Client). For unattended shutdown, use a compatible [Windows NUT service](https://networkupstools.org/docs/man/nut.exe.html) or Ubuntu nut-monitor in netclient mode with a dedicated secondary account. Verify the UPS name, status, communication loss behavior and local shutdown policy before relying on it. Each monitor must follow the UPS actually powering the computer. Keep this outside PortRipple failover. Do not export the UPS over USB/IP.

## Rust CLI and MCP

Run the bundled `portripple` executable, or use the AppImage directly. On macOS the executable is in `PortRipple.app/Contents/MacOS`. On Windows use `portripple.exe`.

```sh
portripple doctor --json
portripple status --json
portripple devices --json
portripple install --apply --json
portripple mcp
```

`install --apply` installs a per-user CLI and MCP copy. Register the returned `command` and `args` in your agent. `rollback --apply` restores its previous copy. On Windows run these commands from a separate distribution. `update` checks the desktop release signature. `update --apply` opens the installer or replaces the running AppImage.

```sh
portripple plan configure printer ipp 631
portripple pool lab primary,backup --apply
portripple pools --json
portripple client @lab 18631
```

The new configuration commands preview by default. Add `--apply` after reviewing. Legacy `share` and `unshare` still apply immediately. Use only paired aliases for interchangeable devices. Pools take effect on the next start. `key-auto` requires a Linux HID socket. Never export a mounted drive.

On Windows, JSON output holds only ASCII and other output follows the console code page.

`mcp` uses stdio. The `portripple_` tools list and share devices, prepare USB devices, create, list, join and end pairings, connect, and switch who uses a device. They are read-only or preview-only by default. Only on a trusted local agent, start `mcp --allow-write` and require user approval before passing `confirm: true`. Connections opened by a tool end with the MCP server. A paused security key can only be resumed by a person, in the app or the terminal menu. Keep driver installation, PIN entry and touch under local control.

## Storage sharing

Keep the volume mounted on the server. In Add share → Folder choose a folder and read-only or read/write access. Click the Read only or Read & write button under Shared to change access. Pair one restricted SSH alias per grant using the existing forced command. On the client choose Other computers → New connection → Folder. Optional shortcuts go in `~/.portripple/storage-hosts`, one alias per line.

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

Use separate aliases for the read-only volume and the writable folder. The latter accepts new files and folders only. Applications that rename or replace files on save may fail. Windows servers require hard links for uploads.

A shared folder works again after the sharing computer restarts and after its drive was plugged in again. A folder that was deleted and made again must be shared again, and so must another drive at the same path. A folder on a filesystem without birth times must be shared again after each restart. Pausing or removing a folder ends a running upload.

While the app transfers a file, it shows the progress and a **Stop** button. A stopped transfer leaves no half file. `storage get` and `storage put` give up after five minutes without data.

### Mount a network volume

Finder uses `mount_webdav` on macOS. Ubuntu GNOME Files needs `gio` and the GVfs DAV backend. Windows File Explorer needs the WebClient service enabled and a free drive letter (experimental).

Folder listings are kept for 2 seconds, and large files are read in parts of up to 8 MB. Both computers need 0.3.6 for reading in parts. File names are sent as Unicode, so the code page of a Windows computer does not change them. Linux names that are not Unicode, such as old GBK or Shift-JIS names, are counted in PortRipple but cannot be opened.

Only copy new files to a writable volume. Existing files cannot be edited, overwritten or deleted. Programs that save through a temporary file cannot save there. Keep your source copy until you have checked the transfer.

- **macOS:** Files that you copy while the other computer does not answer are sent later. **Other computers** shows how many still wait, and this computer has to stay on until then. Files that the other computer refused go to `~/PortRipple/Not sent` (the name follows the language of the app). A read that waits longer than about 75 seconds ends with an error.
- **Linux:** A program that uses the folder path does not hear about a failed upload. GNOME Files and `gio copy` wait and show errors.
- **Windows:** The limit is 50 MB for each file. Use the file window of PortRipple for larger ones, or raise `FileSizeLimitInBytes` of the WebClient service. After an outage of about a minute the copy fails and you can repeat it. File times are not kept. Before 0.5.0, new files arrived empty.

Each volume uses WebDAV on the client’s loopback interface. SSH carries the files across the LAN. Eject or disconnect the network volume when finished. On macOS a mounted share returns at the next login and after a crash, and waits for its server if the server is offline. Ejecting it in Finder stops it until the next login. `portripple storage unmount ALIAS` stops it for good.

### Reconnect a USB drive on Linux

New grants on eligible USB drives record a device fingerprint. To add this stricter check to an older grant, verify the physical drive while both shares still work, then run the following on the Linux server.

```sh
portripple storage remember archive
portripple storage remember drop
```

Reconnect the same drive at the same mount path. PortRipple checks the USB serial number, filesystem UUID and directory identity before allowing access with the original permissions. If the check fails or identifiers are missing, verify the drive and recreate the affected grant. A paused share stays paused. Remount the client volume if needed.

## License

Copyright (C) 2026 PortRipple contributors. PortRipple is free software under the [GNU General Public License](LICENSE), version 3 or any later version. It comes without any warranty. Versions up to 0.5.4 were released under the MIT License and stay available under it. Bundled fonts and libraries keep their own licenses.
