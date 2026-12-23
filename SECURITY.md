# Trust model

Use only on trusted hosts. Keep the state directory private. On Linux and macOS PortRipple refuses a state directory that is world-writable or owned by another non-root user. Run `chmod 700` on a directory you own. Restrict the server account, backend listeners, and each SSH key independently. Local loopback sockets can be reached by other local users. OpenSSH authenticates the machine key. PortRipple cannot authenticate a local browser, person, or web origin.

A compromised FIDO client can request registrations and assertions for arbitrary site names. The server filters commands and rejects reset, PIN changes and credential management. Client software handles PIN entry. If pin-paused appears, disconnect clients and check the key locally before manually removing the marker. A VID/PID identifies a model. Identical models can be substituted. Multiple matches are refused. Never export that same authenticator via raw USB/IP.

Raw USB/IP grants control of the selected device and all of its interfaces. Do not share critical hardware, mounted storage, the keyboard or mouse of the sharing computer, or power management controllers. IPP grants the entire configured port. Unsharing stops future sessions. End active sessions separately.

## Keyboards, mice and wireless receivers

A dedicated receiver, such as the one of an air mouse, may be shared over USB/IP as an experiment. Many receivers also contain a keyboard. The using computer accepts all of its input, so a compromised sharing computer can type commands there, and it can read what the device sends. Pair only computers you trust equally.

usbipd listens on every network address and has no authentication. Anyone who reaches TCP 3240 gets the device without the SSH key. `portripple usb on` and the app block that port with nftables before they start usbipd, and refuse to start it if the rule fails. A usbipd that you start yourself is open to the network until then, and one on another port is not covered. Reloading or stopping the nftables service deletes the rule. `usb keep` checks every two seconds and restores it, or takes the devices back from usbipd if that fails. For a block without such a gap, add the rule to your own nftables configuration too. Local processes on the sharing computer can still reach the port on loopback.

A USB/IP grant records the bus ID, speed, vendor, product, version and class of the device. It leaves out the numbers that change when the device is plugged in again. Another device of the same model in the same port is therefore accepted, and a malicious device can copy these values. Grants from earlier versions stay strict and must be shared again after a change.

`input` shares send key presses and pointer movements over SSH instead of the USB device. Windows cannot tell them from a local keyboard. They do not reach the sign-in screen or administrator prompts, and power and sleep keys are dropped. The sharing computer reads the device exclusively only while another computer uses it.

Switching is off by default. A computer can always replace its own earlier connection to a USB device. PortRipple recognizes it by its network address, so paired computers behind one address translation count as one. With `switching NAME on`, every computer paired with that share can take the device from the one that uses it, and the key and button gestures move a keyboard and mouse to the next computer.

On a diskless Alpine system, `lbu commit` writes the SSH host keys, pairings and authorized keys to the boot medium without encryption. Protect the medium.

## Storage grants and network volumes

Keep the physical filesystem mounted on one server. Bind one restricted SSH key to each grant. Never export that drive over raw USB/IP at the same time. Read/write grants allow creation only. Clients cannot overwrite, rename or delete existing files. An application that saves by replacing files can fail. Revoke the SSH key as well as removing the grant before reusing a share name.

Each client mount exposes a local WebDAV endpoint on IPv4 loopback. Only the SSH connection crosses the LAN. Treat the random mount URL as a capability. It can appear in local process arguments, volume lists and logs. Use a trusted client machine, avoid publishing mount URLs and eject the network volume when finished. On macOS a mount is a per-user LaunchAgent that remounts the share at every login without asking. Run `portripple storage unmount ALIAS` to remove it. Temporary local copies may contain file contents. Allow enough free space and protect the client disk.

On Linux, check the physical device before running `portripple storage remember NAME` for an existing active grant. Automatic recovery relies on USB and filesystem identifiers, the mount path and directory metadata. These checks detect accidental changes but cannot authenticate malicious hardware or a clone. If identification fails, inspect the device and path before granting access again.

Report security issues privately to the maintainer. Omit credentials, PINs, USB reports, private keys and personal account data from reports and public issues.
