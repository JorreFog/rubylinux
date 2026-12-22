# Rubylight for CachyOS Linux

A native Linux port of [Rubylight](https://github.com/RamazanKara/Rubylight), the Moonlight host by
RamazanKara, with a DRM/KMS virtual display kernel module. GPL-3.0-only, like upstream.

**Status: in development.** Read [PARITY.md](PARITY.md) for what works and what does not, and
[TESTING.md](TESTING.md) for what has been run and where. Nothing has been validated on a physical
CachyOS PC or a real GPU yet.

| Document | Contents |
| --- | --- |
| [UPSTREAM.md](UPSTREAM.md) | The pinned upstream commit and what was imported |
| [PARITY.md](PARITY.md) | Feature-by-feature status with evidence |
| [TESTING.md](TESTING.md) | Test ledger: passed, failed, not run |
| [BENCHMARKS.md](BENCHMARKS.md) | Measured against Sunshine, VNC and GNOME's remote desktop, and what could not be measured |
| [docs/linux-known-issues.md](docs/linux-known-issues.md) | What is wrong or unknown, most important first, with steps to reproduce |
| [WORKLOG.md](WORKLOG.md) | Elapsed time, decisions, checkpoints |
| [docs/linux.md](docs/linux.md) | Build, install, run, first test on a real PC, remove, recover |
| [docs/linux-vdisplay.md](docs/linux-vdisplay.md) | The kernel module: design, control interface, recovery |
| [docs/upstream-README.md](docs/upstream-README.md) | Upstream's README, for features and screenshots |
