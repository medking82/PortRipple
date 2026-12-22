![PortRipple](docs/guide/hero.svg)

# PortRipple · USB sharing over LAN

[English](README.md) · [简体中文](README.zh-CN.md) · [繁體中文](README.zh-TW.md) · [日本語](README.ja.md) · [한국어](README.ko.md) · [MIT](LICENSE) · [Security](SECURITY.md)

Share a security key, a print service or a selected USB/IP device with several trusted computers on a LAN. The server chooses what to expose. Each client connects with its own OpenSSH key. New installations have no shares.

[Download PortRipple](https://github.com/medking82/PortRipple/releases/latest)

## Connect computers on your LAN

macOS, Linux and Windows can each serve devices, connect to other servers, or do both. Device support varies by platform. Windows remains experimental. Verify the SSH host fingerprint and restrict each client key to one share.

![Connect computers on your LAN](docs/guide/pair.svg)

<details>
<summary>Choose a service to share</summary>

Use a dedicated IPP endpoint for one printer. USB/IP requires separate drivers and allows one importer at a time.

![Choose a service to share](docs/guide/en/add.webp)

</details>

<details>
<summary>Pair a client</summary>

Give each client a separate SSH key for each share. Configure its alias after checking the server fingerprint.

![Pair a client](docs/guide/en/guide.webp)

</details>

## Use a security key from Ubuntu

In this example a YubiKey stays plugged into the Mac. Ubuntu presents a virtual HID device to the browser. Touch the physical key when prompted.

![Use a security key from Ubuntu](docs/guide/auth.svg)

## Share a drive with two permission levels

Keep the volume mounted on the server. Use `archive` for read-only access to the drive and `drop` for a folder that accepts new files. Neither grant permits overwrite or deletion.

![Share a drive with two permission levels](docs/guide/perm.svg)

<details>
<summary>Set folder permissions</summary>

Choose Storage, select the folder and set access. Create the second share separately.

![Set folder permissions](docs/guide/en/storage.webp)

</details>

<details>
<summary>Browse from a client</summary>

Open Connections → New connection → Storage. Enter the paired SSH alias and choose **Browse** to stay in PortRipple or **Mount** to use the file manager.

![Browse from a client](docs/guide/en/browse.webp)

</details>

### Mount a network volume · 0.3.3

Finder uses `mount_webdav` on macOS. Ubuntu GNOME Files needs `gio` and the GVfs DAV backend. Windows File Explorer needs the WebClient service enabled and a free drive letter (experimental).

![Mount a network volume](docs/guide/mount.svg)

Folder listings are kept for 2 seconds, and large files are read in parts of up to 8 MB. Both computers need 0.3.6 for reading in parts. File names are sent as Unicode, so the code page of a Windows computer does not change them. Linux names that are not Unicode, such as old GBK or Shift-JIS names, are counted in PortRipple but cannot be opened.

Only copy new, non-empty files to a writable volume. Use PortRipple to upload empty files. Existing files cannot be edited, overwritten or deleted. Keep your source copy until you have checked the transfer.

Each volume uses WebDAV on the client’s loopback interface. SSH carries the files across the LAN. Eject or disconnect the network volume when finished. On macOS a mounted share returns at the next login and after a crash, and waits for its server if the server is offline. Ejecting it in Finder stops it until the next login. `portripple storage unmount ALIAS` stops it for good.

## Check for updates

PortRipple asks GitHub for a new version when it starts and once a day. A blue version number in the sidebar means one is available. Nothing is downloaded until you select it, and Appearance has a switch to turn the check off. Windows Setup and AppImage installations update in place. The macOS package and the Ubuntu `.deb` open the system installer.

PortRipple verifies the Ed25519 signature on the GitHub Releases manifest, then checks the downloaded package against its SHA-256 hash.

![Check for updates](docs/guide/upd.svg)

<details>
<summary>Open Appearance and check for updates</summary>

Select Check for updates. Confirm the download and restart the app after installation.

![Open Appearance and check for updates](docs/guide/en/appearance.webp)

</details>

This is an early release. The Rust application uses operating system drivers and OpenSSH. A single executable handles both roles. The server runs one process per authenticated SSH session. There is no public discovery service or cloud relay.

| Capability | macOS | Ubuntu | Windows |
| --- | --- | --- | --- |
| Inventory, share management, IPP client and server | Rust GUI and CLI | Rust GUI and CLI | Rust GUI and CLI |
| Physical FIDO server | Tested with a YubiKey | Requires HID access | Requires HID access, unverified |
| Virtual FIDO for browsers | No | Linux UHID | No |
| Raw CTAPHID client for integrations | Yes | Yes | Yes |
| USB/IP filtering and tunnel | Requires separate drivers | Requires separate drivers | Requires separate drivers |
| Network volumes | Finder | GNOME Files | File Explorer (experimental) |

Windows support is experimental. Building the executable does not verify device drivers or Windows SSH policy. The Windows executable has been tested under Wine. Native Acrylic rendering still needs a Windows hardware check.

## Desktop

Open PortRipple or run `portripple gui [DIR]`. New installations use ~/.portripple. Existing profiles are detected automatically. Keep using the existing profile path in forced SSH commands. Use `portripple native DIR` on macOS for the older Chinese AppKit console. Build with `--no-default-features` for a CLI-only installation.

The interface is available in 16 languages: Simplified and Traditional Chinese, English, Japanese, Korean, Spanish, French, German, Portuguese, Russian, Italian, Indonesian, Vietnamese, Thai, Turkish and Hindi. Chinese and Japanese text uses the character forms of the selected language. Right-to-left scripts such as Arabic are not supported yet. Appearance lets you switch between the built-in background and Desktop, select frosted or liquid glass and adjust opacity. The profile stores these preferences in language and appearance.

Desktop uses macOS window blur with Liquid Glass where available, Windows Acrylic, or a locally decoded GNOME wallpaper on Ubuntu (PNG, JPEG or WebP). On Ubuntu, Desktop shows only the wallpaper. Choose Appearance → Live to see windows behind PortRipple. For real-time Frosted and Liquid effects, enable Blur my Shell (tested with version 78). With unused default application rules PortRipple sets a PortRipple-only whitelist and selects a dynamic pipeline. Switch back to Desktop or Aurora to restore those defaults. If existing rules conflict or the extension is unavailable, Live uses transparency alone. No screen recording is required. Unsupported backgrounds fall back to built-in light patterns. The bundled CJK font subsets are distributed under the [SIL Open Font License](src/desktop/fonts/OFL.txt).

## Installation and updates

[Downloads](https://github.com/medking82/PortRipple/releases/latest) include macOS Apple Silicon, Ubuntu 26.04 x64 and Windows x64. On Ubuntu, download PortRipple-x86_64.AppImage, run `chmod +x PortRipple-x86_64.AppImage` and launch it. The AppImage needs FUSE and does not install drivers. Closing the window minimizes it. Use Appearance → Quit app to exit the console.

From 0.1.1, choose Appearance → Check for updates and confirm the download. The app uses system curl, verifies the Ed25519 signature on update.bin and the SHA-256 digest of the selected package. The installer opens on macOS, Windows and Debian package installs. A writable AppImage replaces itself on disk. Restart after updating. Restart separate background clients when idle. Version 0.1.0 needs a one-time manual upgrade. The packages do not have publisher signatures.

## Build

Use stable Rust 1.95 or newer. Build for the OS that will run the program.

```sh
cargo test --locked
cargo build --release --locked
```

Install target/release/portripple (portripple.exe on Windows) into a trusted executable directory. On all three platforms, run without arguments to manage ~/.portripple or use `portripple gui /absolute/private/directory`. To bundle the console locally on a Mac:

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

Do not configure a RemoteCommand or print messages to stdout. The client requires noninteractive authentication and strict host key checking. Stop a client with Ctrl+C. To revoke future sessions run `portripple unshare "$D" printer`. Remove the matching SSH key and terminate existing sessions to revoke access immediately. Old SSH key entries will regain access if you reuse a share name.

### Printers

Use a dedicated local IPP service for a single printer, such as a USB printer already exposed through a local print queue. The grant includes the **entire port**, including other queues and management endpoints. Do not expose an unrestricted print server.

Run `portripple client lab-printer 18631`. Add the printer using its actual queue path, for example `ipp://127.0.0.1:18631/ipp/print`. Multiple clients can use the same queue. Each local listener allows up to 16 connections.

### Security keys

On a little-endian Linux client with systemd supporting OpenFile and Linux UHID at 10:239, install the binary at /usr/local/bin/portripple. Load uhid. Copy the two systemd units from deploy to /etc/systemd/system. Set SocketUser to the trusted desktop user in the socket unit. The default is root only. Run `systemctl daemon-reload` and `systemctl enable --now portripple-fido.socket` as administrator. Keep /dev/uhid restricted. Run `portripple key lab-key` as the desktop user with an alias paired to the key profile. Stop and disable the socket before uninstalling.

Idle clients can stay connected. The server serializes operations using a shared lock and returns CHANNEL_BUSY for contention. An assertion sequence retains the lock for up to 30 seconds between responses. A PIN exchange spans multiple operations. Avoid simultaneous sign-ins. A key may invalidate another client's ongoing operation. There is no automatic retry of PIN checks. The physical touch belongs to the pending operation, so only authorize requests you recognize.

For integrations, `portripple key-stdio lab-key` exchanges binary 64-byte CTAPHID reports over stdin/stdout. It does not create a browser-visible device.

### Other USB devices

First export the device using an isolated, compatible [USB/IP 1.1.1 backend](https://docs.kernel.org/usb/usbip_protocol.html). Bind it to loopback or block direct network access. On the client run `portripple client lab-scanner 13240` and use an OS importer supporting that port. Example on Linux with vhci_hcd loaded:

```sh
usbip --tcp-port 13240 list -r 127.0.0.1
sudo usbip --tcp-port 13240 attach -r 127.0.0.1 -b 1-2
usbip port
```

Detach the assigned virtual port with the importer before stopping the tunnel. A device has one importer at a time. The server restricts listing and import to the approved bus ID and checks the USB/IP descriptor, including the device number. Reauthorize after changes. Descriptor checks cannot distinguish identical replacements in every case. No driver, kernel module or automatic host detachment is included.

## Validation

Run `cargo clippy --locked --all-targets -- -D warnings` and `cargo test --locked`. The optional test below uses an idle physical key and sends only INIT and GetInfo. It opens a second session while the first remains connected.

```sh
PORTRIPPLE_TEST_VID=1050 PORTRIPPLE_TEST_PID=0406 cargo test --locked --test discovery -- --ignored
```

Local checks covered macOS and Ubuntu builds, a Mac physical key, two concurrent IPP attribute queries over SSH and USB/IP protocol fixtures. Printing paper, physical USB/IP import and end-to-end browser login through this standalone release require hardware validation. This independent project includes no private deployment scripts, account settings or third-party USB server binaries.

## Multiple servers

A Mac or Ubuntu host can serve its own grants and connect to remote services at the same time. Upgrade every endpoint to 0.1.5 or later for pools. In Connections → New connection, enter up to eight separately paired SSH aliases in priority order, separated by commas. Use only interchangeable devices you authorize for the same data. No LAN discovery is performed.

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

`mcp` uses stdio. The ten `portripple_` tools are read-only or preview-only by default. Only on a trusted local agent, start `mcp --allow-write` and require user approval before passing `confirm: true`. Keep SSH pairing, driver installation, PIN entry and touch under local control.

## Storage sharing

Keep the volume mounted on the server. In Add share → Storage choose a folder and read-only or read/write access. Click RO or RW under Shared to change access. Pair one restricted SSH alias per grant using the existing forced command. On the client choose Connections → New connection → Storage. Optional shortcuts go in `~/.portripple/storage-hosts`, one alias per line.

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

Use separate aliases for the read-only volume and the writable folder. The latter accepts new files and folders only. Applications that rename or replace files on save may fail. Windows servers require hard links for uploads.

### Reconnect a USB drive on Linux

New grants on eligible USB drives record a device fingerprint. For existing grants, verify the physical drive while both shares still work, then run the following on the Linux server.

```sh
portripple storage remember archive
portripple storage remember drop
```

Reconnect the same drive at the same mount path. PortRipple checks the USB serial number, filesystem UUID and directory identity before allowing access with the original permissions. If the check fails or identifiers are missing, verify the drive and recreate the affected grant. A paused share stays paused. Remount the client volume if needed.
