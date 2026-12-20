# Optional Fortran matrix multiplication

The host interface adds `numerics.matmul_f64(a, b)` in 0.0.8. The guest uses
the existing protocol 1 records and lists. Document, package and lock formats
are unchanged. A call reads the configured backend (`Effect::Read`) and has
no durable effect. The worker identity is a run input. The guest executable
and its generated Rust contain no Fortran.

## Operator setup

Build the optional output once. Review its build record and pin the worker
digest from that trusted build. The default installation needs no Fortran
compiler. In a checkout with the declared development shell, run

```sh
out=$(nix build --no-link --print-out-paths .#prio-numerics)
cat "$out/build-record"
export PRIO_NUMERICS_WORKER="$out/bin/prio-numerics"
export PRIO_NUMERICS_SHA256=$(sha256sum "$PRIO_NUMERICS_WORKER" | cut -d' ' -f1)
nix develop -c cargo run --locked -p prio-cli -- run numerics/matmul.prio \
  --grant numerics.run:matmul_f64 --report result.json
```

Persist the reviewed lowercase SHA-256 separately when deploying. Recomputing
it from an untrusted replacement at run time defeats the pin. The CLI reads
an absolute regular file path and digest from its own environment. Omit
either to disable the backend. Operators should keep the file on local
storage. Supplying these settings grants nothing. The contract and host
must both name exactly `numerics.run:matmul_f64`. Wildcards do not cover it.

## Values and arithmetic

Each argument has exactly `shape = {rows, columns}` and `data`, a dense list
of finite floats. Dimensions are positive integers. Integers in data,
holes, extra fields and zero extents are invalid. Entry (i,j) is at one-based
position `i + (j-1)*rows`. Multiplying (m,k) by (k,n) gives (m,n).
The [example](../../numerics/matmul.prio) returns shape [2,2] and data
[58.0,139.0,64.0,154.0].

The worker uses IEEE binary64, round to nearest, gradual underflow and no
fast math or contraction. Both signs of zero compare equal. No sign of
an exact zero or bit identity across targets is promised. A non-finite
product fails the entire call. For finite dot products without intermediate
overflow, compare to an independent exact reference using absolute error
at most `k * (2^-52 * sum(abs(a_i*b_i)) + 2^-1074)`. This allows rounding
even when terms cancel. Exactly representable integer products and partial
sums in the examples must agree exactly.

## Limits and failure

Each matrix including the result holds at most 65,536 elements. This bounds
the canonical JSON request and response well below the guest's 64 MiB limit
even with 32 bytes per float. The host checks both input lengths, result
size and work before encoding. Work is m*k*n, at most 2^24 per call and
2^26 per run. At most 32 attempts per run reach the launcher, including
failed attempts. The worker repeats dimension and work checks before
allocation. Each call gets a fresh process, 5 CPU seconds, 10 wall seconds
and the sandbox address-space limit (64 MiB plus 256 MiB stack allowance).
Run cancellation and the enclosing wall deadline also interrupt a call.

The host snapshots at most 16 MiB of executable content plus one overflow
byte and checks the snapshot digest. Bubblewrap copies the verified image
from a descriptor into an empty read-only root. The worker always requires
namespaces, resource limits and a cleared environment, even with guest
isolation disabled. Worker stderr is discarded. The report notes record
the verified digest, worker protocol and attempt count.

| Error kind | Meaning |
| --- | --- |
| `capability.denied` | Missing exact request or grant |
| `numerics.unavailable` | Missing binding, digest mismatch or launcher unavailable |
| `numerics.invalid` | Invalid matrix or incompatible dimensions |
| `numerics.limit` | Size, work, attempt or wall limit |
| `numerics.nonfinite` | Worker reported non-finite arithmetic |
| `numerics.worker` | Sandbox or worker exited unsuccessfully, transport failed or response was malformed |

Cancellation follows the host cancellation protocol. There is no retry,
partial result or alternate backend.

## Private worker protocol 1

Use ASCII records terminated by LF and close stdin after the last record.
A request starts with `1 matmul_f64`, then m, k, n, then all of A and B in
column order. Each dimension occupies one eight-digit uppercase hexadecimal
record. Each float occupies one sixteen-digit uppercase hexadecimal record
of its IEEE bits, most significant digit first. Success starts with `1 ok`,
then m, n and the result elements. Arithmetic failure is the single record
`1 numerical`. Require EOF and successful exit in both cases. Extra data,
a different shape or a non-finite payload invalidates the response.

Run the optional integration test with the worker environment above

```sh
nix develop -c cargo test --locked -p prio-cli --test numerics -- --ignored
```

The manual CI workflow provisions inputs before running this test offline.
