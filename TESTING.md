# Test ledger

Environment for everything below unless a row says otherwise: Ubuntu 24.04 container, 4 vCPU Xeon
2.1 GHz shared with other builds, no GPU, no DRM device, no KVM. **No result here is from physical
CachyOS hardware.** Kernel tests run linux-cachyos in QEMU with software CPU emulation (TCG).

## Upstream baseline (unmodified `d2541088`, Linux)

| Command | Outcome |
| --- | --- |
| `cargo test -p butterpollo-config -p butterpollo-crypto -p butterpollo-input-policy` | passed: 32 + 92 + 311 (crate order as built) |
| `cargo test -p butterpollo-media-policy` | passed: 1699, 4 ignored by upstream |
| `cargo test -p butterpollo-session` | passed: 1483, 1 ignored by upstream |
| `rust/web`: `npm ci && npm run build` | passed |
| `rust/web`: `node --test *.test.mjs` | passed: 842 of 842 |

## Integration rig

| Command | Outcome |
| --- | --- |
| `tests/linux/check-session.sh` (headless sway, PipeWire null sink) | passed: picture moves, 440 Hz tone measured |

## Virtual display crate (userspace fake, no kernel module)

| Command | Outcome |
| --- | --- |
| `cargo test -p rubylight-linux-vdisplay` | passed: 8 unit tests, 1 doc test. Simulated: the fake backend stands in for the driver |
