# Trust model

Use only on trusted hosts. Keep the state directory private. On Linux and macOS PortRipple refuses a state directory that is world-writable or owned by another non-root user. Run `chmod 700` on a directory you own. Restrict the server account, backend listeners, and each SSH key independently. Local loopback sockets can be reached by other local users. OpenSSH authenticates the machine key. PortRipple cannot authenticate a local browser, person, or web origin.

A compromised FIDO client can request registrations and assertions for arbitrary site names. The server filters commands and rejects reset, PIN changes and credential management. Client software handles PIN entry. If pin-paused appears, disconnect clients and check the key locally before manually removing the marker. A VID/PID identifies a model. Identical models can be substituted. Multiple matches are refused. Never export that same authenticator via raw USB/IP.

Raw USB/IP grants control of the selected device and all of its interfaces. Do not share critical hardware, mounted storage, input devices or power management controllers. IPP grants the entire configured port. Unsharing stops future sessions. End active sessions separately.

## Storage grants and network volumes

Keep the physical filesystem mounted on one server. Bind one restricted SSH key to each grant. Never export that drive over raw USB/IP at the same time. Read/write grants allow creation only. Clients cannot overwrite, rename or delete existing files. An application that saves by replacing files can fail. Revoke the SSH key as well as removing the grant before reusing a share name.

Each client mount exposes a local WebDAV endpoint on IPv4 loopback. Only the SSH connection crosses the LAN. Treat the random mount URL as a capability. It can appear in local process arguments, volume lists and logs. Use a trusted client machine, avoid publishing mount URLs and eject the network volume when finished. On macOS a mount is a per-user LaunchAgent that remounts the share at every login without asking. Run `portripple storage unmount ALIAS` to remove it. Temporary local copies may contain file contents. Allow enough free space and protect the client disk.

On Linux, check the physical device before running `portripple storage remember NAME` for an existing active grant. Automatic recovery relies on USB and filesystem identifiers, the mount path and directory metadata. These checks detect accidental changes but cannot authenticate malicious hardware or a clone. If identification fails, inspect the device and path before granting access again.

Report security issues privately to the maintainer. Omit credentials, PINs, USB reports, private keys and personal account data from reports and public issues.
