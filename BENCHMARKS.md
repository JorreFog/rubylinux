# Benchmarks

Work in progress. Method: `tests/linux/bench.py`. Every number is measured by the client or the
kernel, never taken from a host's own report. A stamp drawn into each picture gives its true age when
it comes out of the client's decoder.

**Environment:** 4 vCPU container without a GPU. Host, client, compositor and picture source share
those cores, capture is headless sway, encoding is software (x264). These numbers compare hosts with
each other. They do not predict latency with a hardware encoder, a real display or a network.

## Targets: Sunshine 2026.1214.917 (CachyOS package), median of 3 runs of 10 s

| | 720p60 H.264 10 Mbps | 1080p60 H.264 20 Mbps |
| --- | ---: | ---: |
| Picture age p50 / p95 / p99, ms | 28.9 / 31.7 / 33.8 | 53.5 / 66.0 / 73.1 |
| New pictures per second | 58.7 | 47.0 |
| Gap between new pictures p99, ms | 20.9 | 30.3 |
| Launch to first picture, ms | 293 | 341 |
| Host CPU, % of one core | 93 | 166 |
| Host memory, MB | 261 | 330 |
| Used bitrate, Mbps | 6.5 | 10.4 |
| Luma PSNR, dB | 34.6 | 34.7 |

## Hosts that cannot be measured here

| Host | Why |
| --- | --- |
| Rubylight, Apollo, Vibepollo, Vibeshine, Parsec (hosting), GeForce Experience | Windows only |
| Moonshine, Wolf | need a GPU encoder or a container runtime with GPU access; not packaged by CachyOS |
| Steam Remote Play | closed client and login; no way to read the picture stamp |
