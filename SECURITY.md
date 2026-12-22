# Security

## Reporting a vulnerability

Please report security problems privately, not in a public issue:
**[Report a vulnerability](https://github.com/densbornp/Patchbay/security/advisories/new)**
(needs a GitHub account; only you and the maintainers can see the report).

Helpful to include:

- the Patchbay version, your operating system and how you installed it
- what an attacker could do, and what they need for it
- the steps to reproduce it

Please leave out real passwords, private keys and server addresses.

Patchbay is a spare-time project, so there is no guaranteed response time. Please allow
time for a fix before you publish the details.

## Supported versions

Only the [latest release](https://github.com/densbornp/Patchbay/releases/latest) gets
security fixes.

## What counts

Especially interesting are problems with:

- checking the identity of servers (host keys), also through jump hosts
- passwords and key passphrases: how they are stored, sent or shown
- the in-app update: downloading, checking and installing packages
- text from a server, an imported file or a shared command doing more than it should

Patchbay runs the commands you give it, with `sudo` if you ask for it. That a command can
change or damage a server is therefore not a vulnerability by itself.

Release packages contain a read-only token for this repository, which the update check
uses. It is known that it can be extracted (see [docs/RELEASING.md](docs/RELEASING.md)).
