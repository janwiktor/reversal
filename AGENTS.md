# Working on Reversal

Reversal converts camera raw and DNG scans of film negatives into scene-linear
positive DNGs. The CLI, web UI, Mac app and iOS app share one Rust engine.

## Where to make changes

- Put all conversion logic in [reversal-core](crates/reversal-core/src/). Keep I/O at
  the edges and UI frameworks, servers and host SDKs out of the core. Identical inputs
  and settings must produce bit-identical output. Never overwrite source scans.
- [reversal-cli](crates/reversal-cli/src/) owns the CLI, settings, batches and local
  server. Put shared UI changes in [the embedded page](crates/reversal-cli/ui/)
  (plain HTML, CSS and JavaScript). Keep the server on loopback.
- Limit Swift to [native features](docs/spec.md#architecture). The [Mac shell](packaging/macos/)
  starts the binary. The [iOS shell](packaging/ios/) calls the engine through
  [reversal-ios](crates/reversal-ios/src/) without a server. Run `packaging/ios/loading-icon.sh`
  when [Reversal.icon](packaging/macos/Reversal.icon/) changes.
- Enforce [free version limits](docs/spec.md#free-version-and-reversal-pro) where the
  iOS shell performs each action. Use StoreKit's price. Keep `unlock_all` in sync across
  [Store.swift](packaging/ios/Reversal/Store.swift), [Reversal.storekit](packaging/ios/Reversal.storekit)
  and App Store Connect.

## Conversion and settings

Read the [Conversion Method](docs/conversion-method.md) before changing image code.

- Process linear camera RGB in 32-bit float and preserve highlight headroom. Export
  16-bit linear Rec.2020 with the [LinearRaw writer](crates/reversal-core/src/dng.rs).
  Keep tone curves in the profiles and follow the [DNG tag rules](docs/conversion-method.md#key-dng-tags).
- Measure density relative to the film base per channel. The temporary balance for
  demosaicing is separate from the base used for inversion. For color, map red and
  blue densities to green with per-frame gray curves. For black and white, combine
  the three densities into one. Slide film is out of scope.
- For [scene analysis](docs/conversion-method.md#picture-area-and-film-type), exclude
  edge-connected holder areas from the centered region. A drawn region disables the
  holder mask. Exclude clipped light in both modes.
- Bump `MODEL_VERSION` in [invert.rs](crates/reversal-core/src/invert.rs) when the
  conversion model changes, independently of the release version. Bump `MATCH_VERSION`
  in [migration.rs](crates/reversal-cli/src/folder/migration.rs) only when saved film
  base readings become incompatible. Derive [roll updates](docs/spec.md#opening-a-roll-that-needs-an-update)
  from saved settings before opening frames or resuming a save.

## Development and checks

- Work on feature branches. Use focused commits, imperative subjects and your GitHub
  noreply address. Keep secrets, build output, large scans, agent configuration and
  memory, experiments, scratch reports and plans out of Git. Omit private links and
  internal decision numbers from tracked files, commits and PRs.
- Match local style and avoid unrelated formatting. Prefer small pure functions.
  Name parameters by meaning and units. Comment color formulas. Use American spelling
  and follow the [UI writing conventions](docs/spec.md#writing).

See [Building from source](README.md#building-from-source) for setup, CLI usage and app
builds. [CI](.github/workflows/ci.yml) checks the workspace and also tests the core
without LibRaw. Docs-only PRs skip these checks.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo clippy --locked -p reversal-core --no-default-features --all-targets -- -D warnings
cargo test --locked -p reversal-core --no-default-features
```

- Test every core change with small synthetic images. Compare pixels with a tolerance
  unless testing determinism. Keep real scans in git-ignored `Samples/`.
- Check decoder changes on real scans and DNG writer changes in a raw editor. Test
  shared page and iOS shell changes in the simulator. CI builds the app without running it.
- Run `packaging/macos/test.sh` to test against the bundled LibRaw without pushing.
  Before merging, including Dependabot PRs, run `packaging/macos/local-check.sh` on
  the owner's Apple Silicon Mac with the branch up to date. It tests the last commit,
  builds for the iOS simulator, **pushes the commit** and sets `macOS (local)`.
  Never set that status by hand or connect a Mac as a self-hosted runner.

## Documentation and samples

Edit `docs/` directly. The [wiki workflow](.github/workflows/wiki.yml) replaces the
wiki pages from `main`. Mark every page as a working draft that may change.

- Document behavior, UI decisions and architecture in the [Product Spec](docs/spec.md).
- Keep the [Conversion Method](docs/conversion-method.md) focused on the current
  pipeline, formulas and output. Update the engine and model versions there and in
  [figures.py](docs/images/conversion-method/figures.py). Rerun it when its constants change.
- Record technical choices by topic in the [Decision Log](docs/decision-log.md).
  Include the chosen approach, rejected alternatives, test results, limits and sources.
- Preserve the original settings and results in the [models 7 and 8](docs/model-7-and-8.md)
  and [models 8 and 9](docs/model-8-and-9.md) reports.

Use the [test set and reference conversion definitions](docs/decision-log.md#test-sets-and-reference-conversions).
Publish examples only from the **Main set**, the author's own scans with publication
rights. Remove identifying filenames and metadata. The **Online set** consists of
files shared with the author online. Publication and redistribution of the files and
their conversions are not authorized. Report only measurements and observations.
Describe other tests as ad hoc.

Implement methods independently and describe them on their own terms. Don't name or
compare other converters in docs, comments or commits, or claim a feature matches
another product. You may name DNG readers when reporting compatibility or rendering
tests.

## Licensing and privacy

- Start first-party source files with the [MPL 2.0](LICENSE) Exhibit A notice after
  any shebang or doctype. Omit Exhibit B. Never link GPL or LGPL code. Check MPL and
  app store compatibility before allowing a license in [deny.toml](deny.toml).
  Run `cargo deny check` for licenses and advisories.
- Use LibRaw under CDDL 1.0 in every build. Include LibRaw and Rust crate sources with
  every release. Keep the Adobe DNG and LibRaw notices in sync in About, both
  `Info.plist` files, `--version`, `Read me first.txt` and the [README](README.md#license).
- Process scans locally. Keep [PRIVACY.md](PRIVACY.md), the [privacy manifest](packaging/ios/Reversal/PrivacyInfo.xcprivacy)
  and the App Store's Data Not Collected declaration consistent. Update the manifest
  when adding an API that requires a reason.

## Releases

- Set the release version only in [Cargo.toml](Cargo.toml) under `[workspace.package]`.
  Use a patch for fixes that leave conversions unchanged, a minor for features or DNG
  pixel or tag changes, and a major for 1.0 and later breaking changes. Bump in a
  separate PR or the last commit and run `cargo check` to refresh `Cargo.lock`.
- Let Git supply build identifiers from a full clone. Binaries show the short commit
  hash and `CFBundleVersion` uses the commit count. Keep the hash out of DNGs.
- Tag the merged version bump on `main` as `vX.Y.Z` and push that tag. The
  [release workflow](.github/workflows/release.yml) creates a draft with the signed,
  notarized Mac disk image. Install and launch it on a Mac new to this version before
  publishing. The maintainer decides when to publish a full release.
- Archive in Xcode from clean `main` for internal testing or the release tag for external
  TestFlight and App Store builds. Disable **Manage Version and Build Number**. Upload
  the tagged build before later builds of that version. Publish the release with its
  sources before external distribution.
