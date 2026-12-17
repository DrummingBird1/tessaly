# Code signing policy

The programs in Tessaly's releases are **not code-signed yet**. Windows
SmartScreen may warn about them, and the macOS programs are not notarized.
Tessaly plans to sign its Windows programs through the
[SignPath Foundation](https://signpath.org), which signs open-source
projects for free. This page is the policy that signing will follow. When
signing starts, this line will say so, and the signed releases will carry
it:

> Free code signing provided by [SignPath.io](https://about.signpath.io),
> certificate by [SignPath Foundation](https://signpath.org)

## What is signed

Only programs built from this repository, by this project:

- `tessaly_editor.exe`, the editor
- `tessaly_runtime.exe`, the runtime
- `tessaly-cook.exe`, the asset cooker
- `tessaly_demo.exe`, Beacons, the demo game

They are built from a release tag by the release workflow
([`.github/workflows/release.yml`](../.github/workflows/release.yml)) on
GitHub Actions, from the source at that tag. Nothing built on a personal
computer is signed, and no program by another project is signed with
Tessaly's certificate. Each program says in its file properties that its
product is Tessaly, and which version it is. Every release file also has a
SHA-256 checksum and a build provenance attestation, which link it to the
workflow run that built it:

```sh
gh attestation verify <file> --repo solvaris-studio/tessaly
```

## Team roles

Tessaly has one maintainer today, the project lead
([`GOVERNANCE.md`](../GOVERNANCE.md)), who holds all three roles:

| Role | Who | What it means |
|---|---|---|
| Committers | [DrummingBird1](https://github.com/DrummingBird1) | May change the source without further review |
| Reviewers | [DrummingBird1](https://github.com/DrummingBird1) | Review every pull request from someone who is not a committer before it is merged |
| Approvers | [DrummingBird1](https://github.com/DrummingBird1) | Approve each signing request, by hand, for every release |

Everyone in these roles uses multi-factor authentication on GitHub and on
SignPath. When the project has more maintainers, this table lists them.

## Privacy

This program will not transfer any information to other networked systems
unless specifically requested by the user or the person installing or
operating it.

None of the programs collects data or connects to the network on its own.
The release builds leave out the
[Tracy](https://github.com/wolfpld/tracy) profiler, which listens for a
local connection only when it is built in on purpose
([`docs/PROFILING.md`](PROFILING.md)). The
[privacy notice](../PRIVACY.md) has the details.

## Installing and removing

The downloads are archives that need no installer and change no system
settings. To remove a program, delete its folder. A program installed
with a package manager is removed with the same package manager.
