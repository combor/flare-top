## What this changes

<!-- One or two sentences. Name the milestone (docs/design.md, section 9) if there is one. -->

## Tested by hand

<!-- Tick what you ran; strike through or delete what does not apply. -->

- [ ] `cargo fmt --check`, `cargo clippy --all-targets --locked -- -D warnings` and `cargo test --locked`
- [ ] Against a running Flare server (version: )
- [ ] NVML: a discrete GPU
- [ ] NVML: a multi-GPU box, if available
- [ ] NVML absent (a container without the driver library, or `--no-gpu`)
- [ ] A throttling GPU, or `--demo` (its last GPU throttles)
- [ ] `gh actions-lock` re-run, if a `uses:` line changed

## Left out

<!-- Anything not done or not tested, and why. -->
