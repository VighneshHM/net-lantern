# Branches and releases

```
feature -> test -> main
```

| Stage | What it is | Gate |
|---|---|---|
| **feature** | One piece of work, on a short-lived branch such as `phase-8b-lab` or `fix/dns-miss`. Deleted after it merges. | A pull request into `test`, with CI green. |
| **test** | All finished features together, tested as one build. This is the pre-production stage. | The phase checkpoint (`docs/checkpoints/`) run on a build from `test`. |
| **main** | Production. Stable and released. Users, the site and the private `net-lantern-pro` repo take code from here and nowhere else. | One release pull request from `test`, merged only when the checkpoint has results. |

`test` and `main` are protected in the GitHub settings: pull requests only, the CI check required, no force-push.

## Day to day

1. Branch from `test`: `git switch test && git pull && git switch -c phase-8b-lab`.
2. Open a pull request into `test`. CI runs on it. Merge when it is green.
3. Repeat for the next feature. `test` always builds and passes the tests, but it is not released.

## Cutting a release

1. Build from `test` and run the phase checkpoint on it. Fill in every `Result:` line in `docs/checkpoints/phase-X.md`. If something fails, fix it through a normal feature pull request into `test`.
2. On a branch from `test` (`release/0.2.0`), make the version commit:
   - set `version` in `Cargo.toml` (`[workspace.package]`) and in `apps/desktop/src-tauri/Cargo.toml`;
   - run `cargo update --workspace` at the root and in `apps/desktop/src-tauri` so both lockfiles carry the new version;
   - set the tag in the demo's update check in `scenarios/home.json` (a test fails until it matches);
   - rename `## Unreleased` in `CHANGELOG.md` to `## 0.2.0`, and add a fresh empty `## Unreleased` above it;
   - leave `"version"` out of `tauri.conf.json` (the release check rejects it).
3. Open that branch as a pull request into `test` and merge it.
4. Open the release pull request from `test` into `main`. CI runs again. Merge it with a merge commit.
5. Tag `main` and push the tag:
   ```
   git switch main && git pull
   git tag v0.2.0
   git push origin v0.2.0
   ```
6. The Release workflow checks that the tag is on `main`, checks it matches the crate versions, builds the installer and the standalone exe, and creates a **draft** GitHub release. Read the draft, then publish it. The site's download button follows the latest published release.

A tag that is not on `main` fails the workflow before anything is built.

## Hotfix

If `main` has a bug that cannot wait for what is in `test`:

1. Branch from `main`, fix it, open a pull request into `main`.
2. Merge it, bump the patch version in the same pull request, tag `main` as in step 5 above.
3. Merge `main` back into `test` so the two do not drift.

## Notes

- Only a tag on `main` is a release. Nothing is released by merging.
- The Pages site deploys from `main` only.
- The private repo pins the public engine to an exact tag, never a branch.
- The CI workflow runs on every pull request and on pushes to `main` and `test`.
