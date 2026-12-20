# Development

## Environment

The repository pins its tools with a Nix flake:

```console
$ nix develop
```

gives rustc, cargo, clippy and rustfmt at the release `rust-toolchain.toml`
names, a C compiler and a static C library, bubblewrap, `prlimit`,
PostgreSQL 17, OpenSSL and the reference Lua 5.4.7. `flake.lock` fixes every version.
Use `nix develop --command <command>` for a single command in the same shell.

Without Nix: rustup installs the pinned compiler from `rust-toolchain.toml`;
you also need a C linker with a static libc (`libc6-dev` on Debian and
Ubuntu), `bubblewrap`, `util-linux` with `setsid` and `prlimit`, PostgreSQL 17, OpenSSL with development
headers, `pkg-config` and `lua5.4`. On Ubuntu
24.04 and later, unprivileged user namespaces are restricted by AppArmor;
bubblewrap needs `sysctl kernel.apparmor_restrict_unprivileged_userns=0` or a
profile that allows it.

`prio build` needs the pinned rustc on the search path (or `PRIO_RUSTC`) and,
where the static C library is not on the linker's default path,
`PRIO_STATIC_LIBC` pointing at its directory. The development shell sets both.

Tests put generated fixture data in `target/prio-tests` by default. Set
`PRIO_TEST_SCRATCH` to an absolute, dedicated directory on another filesystem
when that volume cannot hold the fixtures. `CARGO_TARGET_DIR` and
`PRIO_CACHE_DIR` can place Cargo output and the compiled guest runtime there
as well. The test scratch root carries synthetic data only.

## Checks

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
PRIO_REQUIRE_LUA=1 cargo test --locked --workspace
cargo xtask licenses --check
cargo xtask unicode --check
cargo xtask leak-check
git diff --check
nix build --no-link --print-build-logs .#prio
```

CI runs the workspace checks in Nix and verifies the installable package.
The licence and Unicode commands compare generated files with the lockfile
and pinned Unicode Character Database respectively. Without `--check`, each
rewrites its file. CI uses `cargo xtask leak-check --all` for the reachable
history it checks out.

| Variable | Effect |
| --- | --- |
| `PRIO_REQUIRE_LUA=1` | The conformance suite fails if the reference Lua is missing, instead of skipping the comparison. CI sets it. |
| `PRIO_TEST_ISOLATION=none` | Tests run programs without a sandbox. For environments that cannot provide one; an explicit choice, never a fallback. Sandbox tests then report themselves as not run. |
| `PRIO_TEST_POSTGRES=none` | The database tests are left out, and each says `NOT RUN`. Without it they need `initdb`, `postgres` and `psql` on the search path and fail when one is missing. For environments without PostgreSQL; an explicit choice, never a fallback. |
| `PRIO_CACHE_DIR` | Where the compiled runtime is cached. `.cargo/config.toml` points it at `target/` for everything Cargo runs. |
| `PRIO_UCD_DIR` | The Unicode Character Database that `cargo xtask unicode` reads. The development shell sets it. |

What the suites are:

| Suite | Where | What it establishes |
| --- | --- | --- |
| Unit tests | each crate | The parts: tables, number formatting, the pattern matcher, the document parser, the checker, capability decisions |
| Conformance | `tests/conformance`, run by `crates/prio-cli/tests/conformance.rs` | Programs through the whole pipeline. `lua/`: output equals the stated expectation **and** what reference Lua prints. `prio/`: Prio's own semantics. |
| Diagnostics | `tests/diagnostics`, run by `crates/prio-cli/tests/diagnostics.rs` | Documents that are wrong in known ways, and exactly which codes they are reported with, where. Every documented code has a case. |
| Host | `crates/prio-cli/tests/host.rs`, `crates/prio-host` | Isolation, limits, cancellation, capability denial, stale and tampered artifacts |
| Databases | `crates/prio-host/tests/db.rs`, `crates/prio-cli/tests/db.rs` | The `db` namespace against a real PostgreSQL server. The tests start a throwaway server themselves: its data is under `target/`, it listens on a Unix socket only, and it stops with the test process |
| Index | [CLI tests](../crates/prio-cli/tests/index.rs), [store tests](../crates/prio-host/tests/index.rs), [GitHub tests](../crates/prio-host/tests/index_github.rs) | Independent native runs against disposable PostgreSQL, filesystem coverage and freshness, rebuilds and scripted GitHub acquisition |
| Examples | [Examples test](../crates/prio-cli/tests/examples.rs) and workload-specific tests | Checks the corpus and exercises native entry points with expected results, explicit grants and isolated dependencies |
| Documentation | [Documentation test](../crates/prio-cli/tests/docs.rs) | Local Markdown links, example source and documentation fences |
| PNBS | [PNBS fixtures](../tests/fixtures/pnbs/README.md) | Proposed syntax, expected outcomes and payload integrity for the future frontend |

Adding a test: a conformance program is a `.prio` file with a record named
`expect` (see the header of `conformance.rs`). For `lua/`, write the expected
output from the specification and let the reference interpreter confirm it;
if they disagree, one of the three — expectation, implementation, or the
claim that Prio matches Lua here — is wrong, and the answer is never to
delete the comparison. For `prio/`, the expected output comes from
[spec/script.md](spec/script.md) alone. Every row of its tables of
differences from Lua is tested: by a program there when a running program
can show it, by a diagnostics case when it is a rejection.

A diagnostics case is a document that is wrong on purpose and a file beside
it, `name.expect`, that lists every diagnostic it must be reported with as
`CODE LINE:COLUMN` (see the header of `diagnostics.rs`). A new diagnostic
needs a line in [diagnostics.md](diagnostics.md) and a case.

### Documentation and examples

```sh
cargo test --locked -p prio-cli --test docs --test examples --test index --test reconcile
```

Add runnable programs to the [example corpus](../examples/README.md) with
inputs, expected outcomes, dependencies and the grants the user must supply.
Reuse its existing case catalog for offline programs and fixture-based
tests for host integrations. Examples and tests are synthetic. New host
functions need their contract documented in the
[host specification](spec/host-interface.md) and an appropriate runnable
example or test.

Use inline relative Markdown links for repository pages and files. Use the
following Markdown fence info strings for embedded Prio:

| Info string | Intended use |
| --- | --- |
| `prio example=examples/PATH.prio` | A complete copy of a runnable corpus file. The docs test checks the copy, and the example suites run the source. |
| `prio check` | A complete data-only document checked by the current frontend. |
| `prio fragment` | A partial syntax example in the reference. |
| `prio pnbs` | A future-format illustration. Keep full parser fixtures in the [PNBS corpus](../tests/fixtures/pnbs/README.md). |

A machine shared with other work: run one heavy build at a time.

## Layout

```text
crates/prio-rt     guest runtime (std only; linked into every program)
crates/prio-lang   frontend: document, scripts, checks, code generation
crates/prio-host   trusted host: isolation, protocol, capabilities, modules
crates/prio-cli    the prio command and the build driver
xtask              development automation (cargo xtask …)
docs               specifications, architecture, decisions
examples           public example documents
tests              conformance programs and diagnostics cases
```

## Integration

[Issue #24](https://github.com/trioseed/prio-lang/issues/24) proposes a
protected development queue on `dev` and a stable queue on `main`. See
[the decision and cutover checks](decisions/0008-integration.md) before
using this workflow. Activation requires a maintainer and live evidence.
The last readback had only `main`. The current queue can land the bootstrap
PR from a `task/*` branch, including a public fork reviewed by a maintainer,
while `main` is the default and `dev` is absent.

The steps below apply after activation. During cutover, pause submissions.
`start`, `submit` and `sync` check the remote default and stop unless it is
`dev`. Check existing tasks with their owners before switching the primary
checkout to `dev`. A stale checkout must never submit a task to stable.

### A task

One task is one branch `task/<name>` in one worktree, owned by whoever
started it.

```console
$ cargo xtask agent start <name>     # fetch, branch from origin/dev, add a worktree
$ cargo xtask agent submit           # push, open the pull request, mark it for integration
$ cargo xtask agent finish           # after the merge: verify, then clean up
$ cargo xtask agent sync             # bring local dev and worktrees up to date
$ cargo xtask agent status           # tasks, their pull requests and what is safe to do
```

`start` always begins from a freshly fetched `origin/dev`. It records who
owns the task in the worktree's private Git directory (not in the tree), and
marks the worktree as disposable and created by this tooling. The worktree is
made beside the main checkout, in a directory that has the name of the main
checkout's with `-<name>` after it. The owner is the label given with
`--owner` or in `PRIO_AGENT_OWNER`; a task started without one is owned by
`unspecified`.

`submit` refuses a worktree it did not start, one that is not on its task's
branch, and one that is not clean. With `--draft` it opens a draft and does
not mark it. Pull requests are read and written through the GitHub command
line, `gh`, which has to be installed and signed in. Run `cargo xtask
leak-check` before pushing. Its default range still starts at `origin/main`
so it also covers development changes awaiting promotion.

### Which pull requests are integrated automatically

For a completed task in this repository, answer any changes requested,
then use `cargo xtask agent submit`. It marks the open `task/*` → `dev` PR
with `integrate`, checks its current route, label, draft status and head,
and requests auto-merge for that SHA with the author's credentials.
A fork contribution goes through maintainer review and queue admission
without task automation. Reconcile a stacked or retargeted PR with its
owner before submitting. Resolve the parent first and recheck the child
diff, review and CI against its new base.

If the label is removed, a PR becomes a draft or its base changes,
`integrate.yml` can withdraw task auto-merge and dequeue it. Check any
warning and stop the merge if withdrawal failed. Both write workflows
use default-branch code, inspect metadata only and ignore fork heads.
Neither approves or queues a promotion.

### Exact candidates and promotion

`verify` runs without path filters on the PR test merge and again on the
[merge queue](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue).
`cargo xtask candidate` checks the checkout against the event SHA, ref and
parents. A development queue candidate has one parent, potentially the
preceding queued change. A PR test merge has the base and head as parents. Pushing
to a submitted branch can leave auto-merge enabled, so new inputs need
fresh checks. A push or manual verification reports `source verification`.
Neither publishes a release.

To promote, hold changes on `dev` and open one explicit PR from this
repository's `dev` to `main`. Obtain current approval from an eligible
human other than the author. Resolve conversations before a maintainer
queues it. The stable queue check ties its sole entry to the current
approved PR, both branch tips and the exact queued commit. The stable queue
uses a merge commit with `main` first and `dev` second. Both the test merge
and queued commit must have the same tree as `dev`. If the route
or inputs change, stop and obtain fresh evidence. Record the PR, review,
base, head, test and queue SHAs, trees, producer and successful run links.
Confirm the landed tree, both parents, stable push verification and continuous
retention of `dev` before resuming work. Follow the [repeat promotion
procedure](decisions/0008-integration.md#repeat-promotions) before the
next batch.

Only a separately authorized maintainer may tag or publish. Create a tag
from the verified landed `main` SHA and confirm its peeled commit with
`git rev-parse 'TAG^{commit}'`. Never rely on the moving default. The
existing package, milestone and format [version labels](decisions/0007-three-part-version-labels.md)
remain independent.

### After a merge

The `cleanup` workflow deletes the remote branch of a merged pull request if
it is a same-repository `task/*` branch, it has no open dependent PR and
its tip still equals the merged head. The conditional deletion cannot
remove later commits. Both long-lived branches stay in place.

`cargo xtask agent finish`, run by the task's owner, does the local half and
treats its four steps as separate operations, each with its own precondition.
They are taken in this order:

| Step | Precondition |
| --- | --- |
| Confirm the merge | The pull request is merged into `dev`, its merge commit is on `origin/dev` after a fetch, and the head that was merged is the local branch's tip. Squash and rebase merges are recognised from the pull request's record, not from ancestry. |
| Delete the remote branch | No open PR depends on it. It is at the merged tip or already gone, including a concurrent deletion by `cleanup`. Stop if it moved or deletion failed and the branch remains. |
| Remove the worktree | The worktree was created by this tooling and is marked disposable; it is on the task's branch; it has no uncommitted change, none that Git was told to overlook, no untracked file, and no ignored file other than build output (`target/`), which is deleted first. |
| Delete the local branch | The merge is confirmed, so the branch holds nothing that is not on `dev`, and it has not moved since. |

The worktree goes before the local branch, because Git does not delete a
branch that is checked out. If a precondition fails, the step and those after
it are skipped and the reason is printed. `finish` never forces, never resets
and never cleans: a worktree that holds anything it cannot account for stays
where it is, and its branch with it. With `--keep-worktree` the last two
steps are not taken.

`cargo xtask agent sync` fetches, fast-forwards the local `dev` when its
checkout is on `dev` and clean, and reports for each remaining task how far
it is behind. It updates a task branch only when asked (`--update`), by
merging `origin/dev` into it, and only in a clean worktree the caller owns:
one whose recorded owner is the caller's. A task whose pull request is merged
or marked for integration is not updated, because its branch is no longer
edited. A merge that conflicts is aborted and the worktree is left as it was.
It does not rebase, because a submitted branch is shared with its pull
request.

### When something fails

A failure in the queue or in post-merge verification stops there. The
evidence (the run, the logs) is kept, the task is corrected on its branch,
and work that depends on it waits. Nothing is integrated on top of an
unresolved failure.

No one merges with an administrator override. Never skip or weaken a
required check to obtain a merge. The [proposed exception](decisions/0008-integration.md#exceptions)
does not grant authority.
