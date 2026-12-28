# Security

## Reporting a vulnerability

Please do not open a public issue. Use GitHub's private vulnerability reporting instead: the "Security" tab of this
repository, then "Report a vulnerability"
(<https://github.com/madotha/kalibri/security/advisories/new>).

Describe what you found, the version and the steps to reproduce it, using invented data only.

**Never send real data**, also not in a private report: no serial numbers, names, inventories, host names, addresses,
keys, passwords, database dumps or screenshots of a real install. Serial numbers in examples start with `DEMO-`.

## Supported versions

Fixes go into the newest release; older releases get none. The images of the newest release are also rebuilt every
week on the newest digests of their base images, so security updates of the bases arrive with
`docker compose pull` (see the wiki page "Updates").
