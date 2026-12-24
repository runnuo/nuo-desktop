# Development checkout

Before editing, check `git status --short --branch` and `git worktree list`.
Use `runnuo/nuo-desktop` on branch `local` for development, docs and tests.
The primary checkout at `runnuo-release/nuo-desktop` on branch `main` is
reserved for explicitly requested integration, promotion and releases.
Both directories have the same basename. Confirm the branch after resuming.

Preserve pending work. Keep the local Cargo lock and Netune pin adjustments
unstaged. See `runnuo/nuo-lib/docs/dev/guides/worktrees.md`.
