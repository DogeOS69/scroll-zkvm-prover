# OpenVM 2 validation on one RTX 3090

On 2026-12-08, OpenVM 2 reduced the median post-warmup chunk proving-call wall
time from **98.241215956 s to 15.295848896 s**: **6.423× faster**, or **84.4% less
wall time**. Both versions' CUDA smoke proofs, the v2 cached-commit regression,
and the v2 two-proof batch regression passed. The comparison report records
`complete=true`.

## Environment and provenance

- One NVIDIA GeForce RTX 3090, 24 GiB; `CUDA_VISIBLE_DEVICES=0`, `CUDA_ARCH=86`.
- CUDA 12.8.1 environment; `nvcc` reports release 12.8, V12.8.93. Driver
  595.99.02 advertises CUDA compatibility 13.2; that is not the toolkit used.
- Linux x86_64; AMD EPYC 7742 host, cgroup CPU quota approximately 30.72 cores
  and memory limit 243,278,020,608 bytes. Rayon and OMP each use 16 threads;
  Cargo build jobs 8, NVCC threads 2, `RUST_MIN_STACK=16777216`.
- Both checkouts use `nightly-2026-03-17`: rustc 1.96.0-nightly
  `3645249d79dfb136b5d8de3ce153d19d6698d92d`, LLVM 22.1.0.
- v1 baseline: `026c182a99df98ea5c12709fb702631023a65644` (OpenVM 1.7).
  v2: `f7707aa31e6d93fb99c5e5814a87cff04d0519c2` (OpenVM 2.0.2).
  Each checkout retains its recorded native Linux generated executable
  commitments and matching guest assets.

The v2 native build changed only `chunk_exe_commit.rs` and `batch_exe_commit.rs`
relative to the canonical constants imported at `8ff9c905`; VM commitments
match. The canonical Docker build's source was `845c8c21`. These results validate
the archived native assets, not byte-for-byte reproduction of those Docker
assets. Embedded build/toolchain paths can enter loaded guest memory and affect
the executable commitment; the exact cause of this difference was not isolated.
The host Git-revision constant has no identified guest dependency path.

## Measurement and results

Both versions prove the same TsukiV2 `tsuki-base-fee` blocks `1..=7`. Explicit
`get_app_vk()` initialization precedes one discarded warmup, followed by three
proofs in the same process and `Prover`. The primary timer encloses
`gen_proof_universal`: execution/precheck, proof generation, and internal
cryptographic verification. It excludes setup/key initialization, serialization,
and the overlay's subsequent expected-public-input assertion. Compilation occurs
in a separate prepare phase. The overlay calls the prover directly without a
proof-cache helper and checks every returned proof against the expected fixture PI.

| Metric | OpenVM 1.7 | OpenVM 2 |
|---|---:|---:|
| Steady sample 1, s | 97.557105925 | 15.395000667 |
| Steady sample 2, s | 98.339011633 | 15.251983037 |
| Steady sample 3, s | 98.241215956 | 15.295848896 |
| **Steady median, s** | **98.241215956** | **15.295848896** |
| Execution stat median, s | 0.655 | 1.580 |
| Proving stat median, s (auxiliary) | 97.451 | 13.722 |
| Cold test scope, s | 203.205 | 19.030 |
| Full process wall, s | 498.834 | 65.906 |
| Proof payload median, bytes | 2,215,689 | 267,271 |
| Sampled peak GPU memory, MiB | 16,812 | 13,900 |
| Maximum RSS, KiB | 8,519,216 | 1,568,700 |

The exact median ratio is `6.422737085333718`; wall-time reduction is
`84.43031395%`. Cold scope includes setup, task creation, key initialization and
the first proof return, excluding serialization. Full process wall includes
launch/Make/proxy overhead, initialization, warmup, all three steady proofs,
verification and serialization; it excludes compilation. Internal stat timers
have different initialization boundaries across versions and are auxiliary.

Payloads use different codecs: v1 includes bincode `Vec<Proof>` framing, while
v2 uses its native proof codec. GPU memory is device-wide sampling every 500 ms
and can miss short peaks. RSS is GNU time's maximum across the timed process
tree, not a simultaneous sum. There is one process per version; its repetitions
are correlated, so no confidence interval or broader workload/scaling claim is made.
Multi-GPU validation was cancelled.

## Correctness checks

- The repaired driver's `run02` CUDA smoke and measurement phases passed for
  both versions. All eight warmup/steady benchmark proofs have the same task-input
  hash, `0x370049074a60e8853a163ef0443729699157047948c6e3ac3cac353faceed0f5`.
  Archived proof-file SHA-256 values were independently checked.
- The original `make GPU=1 test-e2e-batch` passed with
  `BLOCK_RANGE='1..=1,2..=2'`: one test passed, six filtered out, **46.51 s** test
  time (**48.26 s** outer GNU-time wall). It retains negative checks and
  `trusted_stark_vk()` preinitialization followed by `reset()` before proving
  the same task twice with the same `Prover`, without a reset between proofs.
  Both proofs verify against the trusted batch key and expected public inputs.
  Each reports 9,895,786 cycles; internal proving stats are 6.843 s and 6.648 s.
  These are correctness timings, not the primary chunk benchmark boundary.
- The CUDA-enabled cached-commit unit regression passed in **1.85 s**.

The initial `run01` batch failure was a harness error: the Cargo proxy dropped
the positional `e2e` filter before `--`, ran multiple tests, and hit the global
tracing-subscriber collision. The driver was fixed; `run02` repeated smoke before
measurement. The direct batch pass is separate evidence, not an entry in the
driver's `run02/report.json`. Batch proofs are verified but not saved by this e2e
test; durable batch proof-size measurements are unavailable.

## Reproduction

On a matching Linux CUDA host, create fresh v1/v2 checkouts at the revisions
above under `/workspace/openvm-bench/`. Restore each version's `releases/dev/`
from the evidence bundle and apply its `logs/v1-generated.patch` or
`logs/v2-generated.patch`; keep each asset set with its recorded commitments.
Copy the archived **fixed** `delivery/bench/` driver there. Fetch locked
dependencies in both checkouts before the offline prepare phase. Set
`BENCH_HOURLY_USD` and `BENCH_ALREADY_SPENT_USD` to the new rental's actual rate
and prior spend; the budget gate does not perform cloud teardown.

```sh
cd /workspace/openvm-bench/bench
export CARGO_BUILD_JOBS=8 NVCC_THREADS=2 CUDA_ARCH=86
export OPENVM_RUST_TOOLCHAIN=nightly-2026-03-17
python3 bench.py init --session /workspace/openvm-bench/results/repro01 \
  --v1 /workspace/openvm-bench/v1 --v2 /workspace/openvm-bench/v2 \
  --threads 16 --build-jobs 8 --nvcc-threads 2 --cuda-arch 86 \
  --block-range '1..=7' --batch-range '1..=1,2..=2' \
  --repeats 3 --process-runs 1 --sample-ms 500 \
  --timeout 3600 --prepare-timeout 3600 --budget-usd 20 \
  --hourly-usd "$BENCH_HOURLY_USD" --spent-before-usd "$BENCH_ALREADY_SPENT_USD"
python3 bench.py prepare --session /workspace/openvm-bench/results/repro01
python3 bench.py smoke --session /workspace/openvm-bench/results/repro01
python3 bench.py measure --session /workspace/openvm-bench/results/repro01
python3 bench.py report --session /workspace/openvm-bench/results/repro01

cd /workspace/openvm-bench/v2
export CUDA_VISIBLE_DEVICES=0 RAYON_NUM_THREADS=16 OMP_NUM_THREADS=16
OUTPUT_DIR="$(mktemp -d)" BLOCK_RANGE='1..=1,2..=2' make GPU=1 test-e2e-batch
RUST_MIN_STACK=16777216 cargo test --locked --release -p scroll-zkvm-prover \
  --features cuda --lib \
  prover::deferral::tests::deferral_input_uses_child_vk_pcs_commit_not_circuit_chain_commit \
  -- --exact --nocapture
```

Inspect each stage's exit status before continuing. `prepare` recreates Cargo
proxy links and precompiles the test binaries; measured runs execute those
binaries with the recorded positional test filter, avoiding compilation in the
timed boundary. The archived driver README documents the full setup and checks.

## Evidence and cost

The retained local archive is `work/vast-openvm2/20261208/delivery.tar.gz`, SHA-256:

```text
392f5d751fb4a6c2362f3bd868b87cd7e1cdbe9397f7f18ea42856d63643251c
```

Under extracted `delivery/`, use `results/run02/report.json` and `manifest.json`
for metrics, source/driver/fixture/asset hashes, generated diffs, and environment;
each run directory contains commands, events, raw logs, telemetry and chunk proofs.
Separate correctness evidence is `logs/batch-direct01.{log,time,exit}` and
`logs/cached-commit-unit.{log,exit}`. `logs/v2-generated.patch` records the native
EXE differences. The original archive is retained unchanged; local extraction
omitted absolute Cargo proxy symlinks only.

The $20 budget covered one rental, which was destroyed and confirmed absent
after validation. Its 43.5764-minute lifetime at $0.4362962963/hour gives an
approximately **$0.32 compute-and-disk estimate**, excluding small traffic charges;
this is not a settled invoice. The driver's conservative budget estimates are
not cloud billing. No new CI queries or local proving/guest builds were needed
to assemble this report.
