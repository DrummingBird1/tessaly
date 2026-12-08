# Packaging

What the release workflow (`.github/workflows/release.yml`) uses to build
the downloads of a release, and the templates for package managers. Nothing
here is submitted anywhere automatically: the project lead does that by
hand, after publishing the GitHub release, as described below.

| Path | What it is |
|---|---|
| `package.sh` | Packages one platform's release binaries into archives with a README and the licenses |
| `bundle.sh` | Combines the editor, runtime and cooker archives of each platform into one, the download |
| `dist/` | The READMEs of the archives, and the launcher of Beacons, which points the game at its assets |
| `about.toml`, `about.hbs` | The [cargo-about](https://github.com/EmbarkStudios/cargo-about) settings that write `THIRD-PARTY-LICENSES.html`, the notices of the libraries built into the programs |
| `changelog-section.sh` | Prints a release's section of `CHANGELOG.md`: the release notes |
| `downloads-notes.sh` | Prints the Downloads section that ends the release notes |
| `fill-manifests.sh` | Fills the templates below with a release's version and checksums |
| `winget/` | A [winget](https://github.com/microsoft/winget-pkgs) manifest for the editor, from the bundle |
| `scoop/` | A [Scoop](https://scoop.sh) manifest for the editor, from the bundle |
| `homebrew/` | A [Homebrew](https://brew.sh) cask for the editor on Apple silicon, from the bundle |
| `aur/` | An [AUR](https://aur.archlinux.org) `PKGBUILD` for the editor (`tessaly-editor-bin`), from the bundle |

## The archives

Each release has, for `windows-x86_64` (`.zip`), `linux-x86_64` and
`macos-arm64` (`.tar.gz`):

- `tessaly-<version>-<platform>`: the editor, the runtime and the cooker in
  one folder, with the editor's sample project (`demo`).
- `beacons-<version>-<platform>`: the demo game with its assets and a
  launcher (`beacons` or `beacons.cmd`).

and `beacons-<version>-android-arm64.apk`, `SHA256SUMS.txt` and a build
provenance attestation for every file: eight files in all.

`package.sh` makes an archive for each program
(`tessaly-editor-<version>-<platform>`, `tessaly-runtime-…` and
`tessaly-cook-…`), and `bundle.sh` combines them into the first one above.
The release workflow then removes the three. Try the packaging on your machine
with the binaries of a release build (on Windows, in Git Bash):

```sh
cargo build --release -p tessaly_editor -p tessaly_demo -p tessaly_cook -p tessaly_runtime
packaging/package.sh 1.0.0 linux-x86_64 target/release dist
packaging/bundle.sh 1.0.0 dist
```

1.0.0 and 1.0.1 were released with the three archives as well. The
**Trim a release** workflow (`.github/workflows/release-trim.yml`), run by
hand with a release's tag, removes them once the release has its bundles,
and writes its `SHA256SUMS.txt` and Downloads notes again. (1.0.0 got its
bundles from the release's own archives, with a workflow this one
replaced.)

## Filling the templates

The templates hold placeholders such as `@VERSION@` and
`@SHA256_WINDOWS_X86_64@`. The release workflow fills them and uploads
them as the workflow artifact `release-notes-and-manifests`. To fill them
yourself from a published release:

```sh
gh release download v1.0.0 --pattern SHA256SUMS.txt
packaging/fill-manifests.sh 1.0.0 SHA256SUMS.txt manifests
```

The download URLs in the manifests work only once the release is
published, so submit them after that.

## Submitting

Each package manager needs an account of its own and is a public action
in the project's name, so the project lead does it.

**winget.** Fork [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs),
copy `manifests/winget/manifests/t/Tessaly/Editor/<version>` into the same
path, check it with `winget validate --manifest <folder>` and
`winget install --manifest <folder>` on Windows, and open a pull request.
`wingetcreate submit <folder>` does the fork and the pull request in one
step. For later releases, `wingetcreate update Tessaly.Editor --version
<version> --urls <zip url> --submit` is enough.

**Scoop.** Official buckets take only well-known programs, so start with
the project's own bucket: a repository such as `DrummingBird1/scoop-tessaly`
with `bucket/tessaly-editor.json`. Users then run
`scoop bucket add tessaly https://github.com/DrummingBird1/scoop-tessaly`
and `scoop install tessaly-editor`. The manifest's `checkver` and
`autoupdate` let Scoop's tools update it for later releases.

**Homebrew.** Put the cask in a tap, a repository named
`DrummingBird1/homebrew-tessaly`, as `Casks/tessaly-editor.rb`; users run
`brew install --cask drummingbird1/tessaly/tessaly-editor`. Check it with
`brew audit --cask --strict drummingbird1/tessaly/tessaly-editor`. The
official `homebrew/cask` repository requires signed and notarized programs,
and macOS blocks unnotarized downloads, so notarizing the macOS binaries
(an Apple Developer ID) comes first.

**AUR.** With an AUR account and its SSH key:

```sh
git clone ssh://aur@aur.archlinux.org/tessaly-editor-bin.git
cp manifests/aur/PKGBUILD tessaly-editor-bin/
cd tessaly-editor-bin
# Add your name to the Maintainer line, then:
makepkg --printsrcinfo > .SRCINFO
makepkg -si                     # builds and installs it, as a test
git add PKGBUILD .SRCINFO && git commit -m "Update to <version>" && git push
```

## Not packaged yet

- The macOS programs are plain binaries, not signed or notarized `.app`
  bundles. Users who download them with a browser remove the quarantine
  attribute (`xattr -d com.apple.quarantine <program>`).
- The Windows programs are not code-signed, so SmartScreen may warn when
  they are first started. They link the Visual C++ runtime dynamically
  (Rust's default), so they need the Microsoft Visual C++ Redistributable;
  linking it statically (`-C target-feature=+crt-static`) also needs Jolt's
  CMake build to use the static runtime, which is not tried yet.
- The Android APK is signed with the key in the repository secrets
  (docs/RELEASING.md) and is not on Google Play.
- The crates are published to crates.io by hand (docs/RELEASING.md).
