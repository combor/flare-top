# Contributing

`docs/design.md` describes the design and the milestones. Changes are committed directly to `main`; the project uses no feature branches or pull requests. CI runs on every push to `main`.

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

## Testing by hand

The commit that completes a milestone lists in its message what was tested by hand, and anything left out:

- `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` and `cargo test --locked`
- against a running Flare server, naming its version
- NVML: a discrete GPU; a multi-GPU box, if available; NVML absent (a container without the driver library, or `--no-gpu`)
- a throttling GPU, or `--demo` (its last GPU throttles)
- `gh actions-lock` re-run, if a `uses:` line changed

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
