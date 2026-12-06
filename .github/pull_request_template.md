## What and why

<!-- What does this change, and why is it needed? Link the issue or RFC. -->

## How it was tested

<!-- Commands you ran, platforms and GPUs you tried, and what you could not check. -->

## Checklist

- [ ] Every commit is signed off (`git commit -s`): the Developer Certificate of Origin, see CONTRIBUTING.md. CI rejects commits without it.
- [ ] These pass locally (CI runs them on Windows, Linux and macOS):
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
  - `cargo doc --workspace --no-deps` with `RUSTDOCFLAGS="-D warnings"`
  - `cargo deny check`
- [ ] New `unsafe` blocks have `// SAFETY:` comments
- [ ] GPU code runs without Vulkan validation errors, and rendering changes have image tests
- [ ] Documentation, the guide (`docs/guide`) and the relevant ADR, if any, are updated
- [ ] `CHANGELOG.md` lists the change, and any breaking change under "Breaking changes"
