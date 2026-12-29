# Development checkout

Before editing or resuming, run `git status --short --branch` and
`git worktree list`. Confirm the path and branch for the requested task.

- Use `runnuo/workspace/nuo-desktop-local/` on `local` for development,
  documentation and tests.
- Reserve `runnuo/main/nuo-desktop/` on `main` for explicitly requested
  integration, promotion or release work.

Preserve pending changes. Keep local Cargo lockfile and Netune pin
adjustments unstaged. See the [linked checkout guide](README.md#linked-development-checkout).
