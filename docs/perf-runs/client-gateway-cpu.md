# HTTPgres client and gateway CPU profiles

Compared with 7d1dc0b on Apple Silicon, Node 26.12.0 and Rust 1.100.1. These are isolated elapsed times per operation. Both tests exclude HTTP connections, PostgreSQL, pooling, Cloudflare and real network latency. The encoder test also excludes PostgreSQL row decoding. No application-level speedup is inferred.

## Gateway encoder

The fixture builds a cached eight-column text plan and emits a bounded Neon JSON envelope with one array row. Each case reports the median of seven loops. The optimized build borrows column metadata and pre-serialized fields, reserves space for the field data, and scans eight bytes at a time for JSON escapes. A scalar fallback handles the tail and escape sequences. A first attempt regressed quote-heavy text and was discarded.

| Cell content | Baseline | Optimized | Time saved |
|---|---:|---:|---:|
| One byte | 966 ns | 481 ns | 50% |
| 288 bytes of plain text | 3858 ns | 937 ns | 76% |
| 300 bytes of quoted JSON text | 5805 ns | 2993 ns | 48% |

![Gateway encoder CPU samples](gateway-encoder.svg)

The profile used in-process macOS SIGPROF samples with frame pointers and atos symbolization. The graph groups inline and allocator frames by operation and omits runtime startup frames. Unresolved samples are retained. Absolute sample counts depend on run duration. The optimized profile still includes field ownership for the returned structured result and output buffer writes.

## TypeScript SDK

The same fixed Fetch stub returns a JSON string with eight fields. Timings include parameter preparation, request serialization, JSON parsing and type conversion. Each entry is the median of three alternating process runs, each reporting the median of seven loops following warm-up.

| Result | Baseline | Optimized |
|---|---:|---:|
| 1 object | 2.12 µs | 1.83 µs |
| 1 array | 2.11 µs | 1.80 µs |
| 40 objects | 16.29 µs | 15.37 µs |
| 40 arrays | 13.97 µs | 13.37 µs |
| 500 objects | 185.49 µs | 185.60 µs |
| 500 arrays | 157.33 µs | 158.33 µs |

![TypeScript CPU samples](typescript-client.svg)

V8 samples concentrate in execute, which includes JSON parsing and serialization. The SDK avoids timing work when no callback is set and reuses the exclusively owned parsed row arrays. The 500-row cases are effectively flat with small regressions in the medians. No claim is made for large results. No change to the wire format is required.

## Repeat the microbenchmarks

```sh
CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 cargo run --release -p httpgres-pool --example encoder_cpu
npm --prefix drivers/typescript ci
npm --prefix drivers/typescript run build
node --cpu-prof scripts/perf/client-cpu.mjs
```

Use identical compiler settings on both revisions. For the old revision copy the example and omit the stages module, which only exists in the optimized revision. Use a native sampling profiler on the example binary to inspect the encoder. The recorded Rust profiles used release debug information, frame pointers and a temporary in-process sampler. The standalone example has no profiler dependency.

## Interpreting timing

Enable `--server-timing` to observe stages. `total` measures the handler through result construction. `pool` includes checkout and connection establishment. `db` estimates time suspended while polling query execution, including scheduling delay. It cannot measure PostgreSQL CPU time. `prepare` overlaps execution waiting. `gateway` subtracts pool and suspended execution time from total. `auth` and synchronous `encode` are components of gateway time. Do not add all fields together. Sub-microsecond stages can round to zero. Earlier gateway readings could include database waits.

The TypeScript hook measures from request serialization through result shaping, with headers, body download, and decode intervals. Response size is measured as decoded UTF-8 bytes. Rust and Python transport hooks include JSON deserialization and exclude final object shaping.
