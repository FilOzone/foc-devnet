# CI Dependency Profiles

`dependencies.toml` is the central manifest for runtime defaults and CI
dependency selection. Its resolver is located in `scripts/resolve-dependencies.py`.

## Profiles

The manifest's top-level `profiles` object defines which names the resolver
accepts. The [PR workflow](../.github/workflows/ci_pull_request.yml) uses
`default`. The [nightly workflow](../.github/workflows/ci_nightly.yml) has an
explicit matrix for `stability`, `frontier`, and selected
`stability-frontier-*` profiles. Adding a profile to the manifest makes it
resolvable but does not schedule it; add a matrix entry if nightly CI should
run it.

- `default`: used by PR CI, a known-working set of client versions.
- `stability`: used by nightly CI to test stable releases.
- `frontier`: used by nightly CI to test branch heads.
- `stability-frontier-lotus`: used by nightly CI to test stable releases
  except Lotus, which is resolved from `frontier`.
- `stability-frontier-curio`: used by nightly CI to test stable releases
  except Curio, which is resolved from `frontier`.
- `stability-frontier-filecoin-services`: used by nightly CI to test stable
  releases except filecoin-services, which is resolved from `frontier`.
- `stability-frontier-pdp`: used by nightly CI to test stable releases except
  PDP, which is resolved from `frontier`.

Components can define `default`, `stability`, and `frontier` selections. When a
profile selects a component profile that the component does not define, the
resolver uses that component's `default` selection unless the profile explicitly
overrides that component. A profile's `base` must match a selection defined by at
least one component; unknown bases are rejected rather than falling back to
defaults for every component.

Top-level profile definitions have a `base` component profile and can override
specific components:

```toml
[profiles.stability-frontier-curio]
base = "stability"
curio = "frontier"
```

In that example, Curio resolves from its `frontier` selection while every other
component resolves from `stability`. Mixed profile names are not generated
automatically.

## Component Fields

Top-level component fields:

- `git`: Git repository URL.
- `npm_package`: npm package name, for components that are resolved through npm
  or pkg.pr.new previews.
- `default`, `stability`, `frontier`: component profile selections.

Profile selections are inline TOML tables. The resolver infers the strategy from
the keys present in each selection.

### `bundled`

Use the component bundled by another dependency and pass no runtime override to
`foc-devnet init`. PDP uses this in the `default` profile so the runtime default
continues to use filecoin-services' bundled submodule.

```toml
default = { bundled = true }
```

### `git_commit`

Use an exact Git commit SHA.

```toml
default = { commit = "fadc836e65804311aca3bd2276861acabe42313f" }
```

### `git_branch`

Resolve a branch head to an immutable commit SHA before the run starts.

```toml
frontier = { branch = "master" }
```

The resolved metadata records both the branch name and the exact commit.

### `git_tag`

Resolve a Git tag to an immutable commit SHA. `tag` can be an exact tag:

```toml
default = { tag = "v1.2.3" }
```

`tag` can also be a pattern. Pattern selections choose the latest matching tag:

```toml
stability = { tag_pattern = "v*" }
```

By default, pattern selections exclude prerelease tags such as `-rc`, `-alpha`,
`-beta`, and development tags. Set `include_prereleases` to include them:

```toml
stability = { tag_pattern = "v*", include_prereleases = true }
```

### `git_submodule`

Resolve a git submodule gitlink from a tag or tag pattern in another repository.

```toml
stability = { submodule_git = "https://github.com/FilOzone/filecoin-services.git", tag_pattern = "v*", path = "service_contracts/lib/pdp" }
```

The resolver first resolves `submodule_git` and `tag_pattern` with the same
rules as `git_tag`, then reads `path` from that tree and records the submodule
gitlink SHA as the selected component commit. PDP uses this to pin the same
bundled PDP gitlink as the selected filecoin-services stability tag, even in
mixed profiles that override filecoin-services itself.

### `npm`

Resolve an npm version, range, or dist-tag to a concrete package version.

```toml
default = { npm = "1.0.1" }
```

The `npm` field can also be an npm dist-tag:

```toml
stability = { npm = "latest" }
```

The resolver records the concrete package version selected at resolution time
and npm `gitHead` when available.

For `synapse-sdk`, npm resolution also records exact compatible versions of
`@filoz/synapse-core` and the `viem` peer dependency. The scenario installs that
set into a temporary consumer project.

### `pkg_pr_new`

Resolve a branch head to an immutable commit, then install the packages built
for that commit by pkg.pr.new:

```toml
frontier = { pkg_pr_new = "master" }
```

This strategy is used for Synapse frontier runs. The resolver records the exact
commit and constructs commit-pinned preview URLs for `@filoz/synapse-sdk` and
`@filoz/synapse-core`. The scenario installs those built packages in the same
temporary npm consumer used for released versions.

## Overrides

Some profile selections can include an optional `overrides` object. Each entry
maps a package name to a `version` and a `reason` explaining why the override
exists:

```toml
default = { npm = "1.1.1", overrides = { nanoid = { version = "3.3.13", reason = "nanoid 5.x is ESM-only and breaks the CJS build" } } }
```

Overrides are explicit profile policy. Both `version` and `reason` are required
non-empty strings; the resolver rejects any override missing either field, so an
override cannot be added without documenting why. The reason is logged when the
override is applied. The resolver does not infer overrides from package metadata.

Overrides are currently allowed only for npm-installed `synapse-sdk` and
`filecoin-pin` selections. They are written to the temporary consumer
`package.json`.

## Current Boundary

`resolve-dependencies.py` resolves metadata. It does **not** install
components.

The [reusable CI workflow](../.github/workflows/ci_run.yml) passes the
resolved source overrides to `foc-devnet init` for Lotus, Curio,
filecoin-services, and optionally PDP. The
[Synapse runtime](../scenarios/synapse_runtime.py) and
[filecoin-pin scenario](../scenarios/test_multi_copy_upload.py) consume the
metadata when installing their own dependencies.

### Resolver Commands

From the repository root, with Python 3, Git, and npm available:

```sh
metadata="$(mktemp)"
python3 scripts/resolve-dependencies.py resolve \
  --profile stability --output "$metadata"
```

To verify a CI checkout, run the command below **after** `foc-devnet init`
has prepared the repositories for the resolved profile. This checks the Git
commits against the metadata and writes the verified commits back to it.

```sh
python3 scripts/resolve-dependencies.py verify --metadata "$metadata"
```

By default, `verify` looks under `~/.foc-devnet/code`; pass `--code-dir` if
the checkouts are elsewhere. The reusable workflow shows how to use
`--github-output` and `--github-env` to pass the resolved settings to CI steps.

## Local Checks

Install Rust with `rustfmt` and `clippy`, Python 3, and Black (for example,
with `pipx install black`). The lint script skips checks whose tools are
missing. From the repository root:

```sh
FIX=0 ./scripts/lint.sh                  # check only, as in PR CI
cargo test --all-targets --all-features
```

Run `./scripts/lint.sh` without `FIX=0` to apply formatting fixes. To run the
dependency resolver unit tests on their own:

```sh
python3 -m unittest discover -s scripts/tests -p 'test_*.py'
```

Optionally install the pre-commit hook with
`./scripts/install_precommit_hooks.sh`. It runs the lint script in auto-fix
mode by default, so review and stage any formatting fixes separately. The
installer leaves an existing hook in place unless you pass `-f`.
