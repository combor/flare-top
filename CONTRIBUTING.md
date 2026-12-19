# Contributing

`docs/design.md` describes the design and the milestones. Work on a branch and open a pull request; do not push to `main` directly.

## Build and check

Rust 1.88 or later.

```sh
cargo build
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo fmt --check
cargo deny --locked check    # needs cargo-deny 0.22.3: cargo install --locked cargo-deny@0.22.3
```

CI runs the same commands, plus a build on Rust 1.88, tests on x86_64 and aarch64, `zizmor` over the workflows and a check of `.github/workflows/actions.lock`.

## Rules

- flare-top only watches: HTTP `GET` requests and NVML read calls. It never changes Flare or a GPU.
- The code is flare-top's own. Do not copy code from Flare, including its built-in dashboard.
- No Python anywhere in the repository, including scripts and CI helpers.
- No `unsafe` code; the lint forbids it.
- Documentation describes the current state, not its history.

## GitHub Actions

Workflows name each action by a release tag, such as `actions/checkout@v7.0.1`. [`gh actions-lock`](https://github.com/github/gh-actions-lock) pins every tag, including those used inside composite actions, to a commit in `.github/workflows/actions.lock`:

```sh
gh extension install github/gh-actions-lock
gh actions-lock            # after any change to a `uses:` line; commit the lockfile with it
```

Dependabot's pull requests for GitHub Actions change `uses:` lines but cannot regenerate the lockfile, so the "Action lock" job fails on them. Check out the branch, run `gh actions-lock`, and push the updated lockfile.
