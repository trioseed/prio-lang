# 0008. Integrate tasks separately from stable Prio releases

Proposed for [#24](https://github.com/trioseed/prio-lang/issues/24).
The [shared standard](https://github.com/trioseed/.github/issues/11)
is awaiting adoption. Record the adopted revision and any exceptions
on #24 when the maintainer accepts the policy.

## Starting point

On 16 December 2026, `main` was the only branch and the default. There
were no open PRs or queued changes. [Rule 28367002](https://github.com/trioseed/prio-lang/rules/28367002)
targets **the default branch**. It requires a PR, zero approvals, the
GitHub Actions `verify` check (App 15368), a squash queue, and blocks
deletion and force pushes. Auto-merge was enabled. GitHub's automatic
head deletion was off. The task cleanup workflow handles eligible heads.

[PR #41](https://github.com/trioseed/prio-lang/pull/41) passed
[queued verification](https://github.com/trioseed/prio-lang/actions/runs/49423501413)
and [stable verification](https://github.com/trioseed/prio-lang/actions/runs/49424348184)
at `0fe62ab08c1837f64a114ab379ebbc58970c4dd9`. This establishes the
old queue baseline. The [v0.3.0 tag](https://github.com/trioseed/prio-lang/releases/tag/v0.3.0)
points to `d42204ae15c8219f015a756aa1af88c65d35cf4c`.

## Cutover and rollback

1. Have the maintainer review the bootstrap PR under the existing queue.
   Freeze submissions and record open stacks, queue entries, task owners
   and `cargo xtask agent status`. Finish merged legacy tasks with their
   original tooling. Keep all other worktrees and coordinate individual
   retargeting. Save the settings, branch SHAs and effective rules.
2. Use the checked landed commit as the seed. Protect **explicit**
   `refs/heads/main` before removing any reliance on the default selector.
   Protect `refs/heads/dev` at creation. Preserve PR-only writes, deletion
   and force-push restrictions, no bypass and required `verify` from App
   15368 on both. Preserve the squash `ALLGREEN` queue (60 minutes, up to
   five builds and merges on `dev`). Serialize `main` to one build and
   one merge. Create `dev` from the exact seed only if absent. Reconcile
   an existing ref with its owners.
3. For `main`, require at least one independent approval from an eligible
   human team on every path, last-push approval, stale review dismissal
   and conversation resolution. Disable workflow approval of PRs.
   Require maintainer review of CI, build inputs, ownership and integration
   tooling changes on `dev`. An Actions check name and App ID cannot
   authenticate a particular workflow. Require a trusted workflow or
   independently controlled check binding the PR, source repository,
   candidate, queue entry and successful verification to reviewed code.
   An approved review state alone does not establish a human identity.
4. Rehearse both queues and rollback in an isolated mirror first. Include
   a fork named `dev`, another task sharing the head, edited bases, stale
   approvals, absent, skipped and failed checks, and rejected direct,
   force and deletion writes. Confirm that GitHub exposes the matching
   [queue entry](https://docs.github.com/en/graphql/reference/pulls#mergequeueentry)
   and that two successive releases work. If eligibility, identity or
   enforcement cannot be established, defer activation.
5. Check every default-sensitive consumer. [Prio Modules](https://github.com/trioseed/prio-modules/tree/c464e5d866588a5a45c8dfc2b4282e70fd93fa9f)
   and [Typography](https://github.com/trioseed/typography/tree/da168c1acd70369f0479b1fff0063a9411fcf07b)
   use `prio` on PATH. Run both `scripts/check.sh` scripts and Typography's
   `scripts/test-resolver.py` with the stable binary. Pin installations
   to `main` or a reviewed commit and lock reproducible inputs.
6. Only after qualification, change the default under maintainer control.
   [Force-push restrictions](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/available-rules-for-rulesets#block-force-pushes)
   can prevent this change. Stop if it would need a bypass. Recheck
   `git ls-remote --symref origin HEAD refs/heads/main refs/heads/dev`,
   `gh api repos/{owner}/{repo}/rules/branches/BRANCH` for each branch,
   the rulesets, queue and cleanup settings. Refresh clones with
   `git remote set-head origin -a`. Run the [development and promotion
   sequence](../development.md#integration), including a documentation
   change. Check branch activity for topic deletion and for any deletion
   or restoration of `dev`. Attach public-safe evidence to #24.
7. On failure freeze both queues and publication, keep both refs, save the
   failed candidate and protect pending work. Restore the last verified
   default only through an authorized, protected settings change. Keep
   the stable route closed. Restoring the default alone does not resume
   the old workflow. Reconcile or revert through reviewed queue changes
   before reopening. Never reset either branch or replace a published tag.

## Repeat promotions

A squash does not carry the parents of its source branch. Squashing a
sync PR cannot bring `main` into `dev` ancestry. In a disposable repository,
promoting a line change and then editing that line again produced a conflict
on the second promotion. Test the actual pair with
`git merge-tree --write-tree origin/main origin/dev`. Require a clean result
matching the `dev` tree. Stop on conflict.

Keep squash as the default. Where ancestry reconciliation is necessary,
obtain a separate maintainer decision for a reviewed, ancestry-preserving
sync through the `dev` queue. Qualify its merge method and candidate
verification in isolation before enabling it. Check that the stable tip
is an ancestor of the result. Keep `main` squash-only. No task switches
queue methods, writes a protected ref directly or rewrites history.

## Exceptions

Administrator overrides remain prohibited. A future maintainer proposal
could allow a named human to present equivalent verification during a
provider outage only if an adopted platform mechanism preserves the PR,
queue, independent review and route controls. Require the exact PR,
candidate, affected checks, reason, substitute results or residual risk,
expiry and follow-up owner. No such mechanism is active. Agents cannot
approve changes, invoke an exception or relax a rule.
