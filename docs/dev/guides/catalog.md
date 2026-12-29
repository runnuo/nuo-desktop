# Desktop marketplace

Open **Marketplace** in the sidebar or press Ctrl+Shift+X. On Home, choose **Browse packages** beside the workspace picker. When the sidebar is hidden, the title bar has a Marketplace button. Browsing preserves the current thread and draft.

Search by name, ID, description, publisher or endpoint. Ctrl+F selects the search text. Narrow the results by category or choose **Installed** to see installed catalog packages. If a search has one available result, Enter opens it. Esc returns from review to the results. In the catalog, Esc clears the search first and returns to the workspace when the search is empty. The back arrow preserves your search and category for the next visit.

On Linux x86-64 the shared [marketplace client](https://github.com/runnuo/nuo-lib/blob/v0.0.3/crates/nuo-host/src/marketplace.rs) verifies the signed schema 3 catalog using a pinned HTTPS origin and Ed25519 key. [Nuo Hub](https://runnuo-hub.github.io/registry/) revision 5 lists 32 packages across 11 providers, 5 tools, 8 agents, 1 skill, 5 workflows and 2 bundles. The optional offline catalog includes 21 packages covering the same providers and tools, four agents and the `release-review` skill.

Desktop uses a valid signed cache first. Choose **Refresh catalog** to check for updates. On first use, Desktop allows six seconds for the network request before trying the offline catalog if available. Once a profile has accepted a signed revision, Desktop requires a valid signed catalog. If the saved copy is incompatible, expired, damaged or missing, Desktop automatically requests a signed refresh. Connect to the network and keep the existing profile and revision record intact.

Use `./scripts/dev/build-and-install.sh --online-only` to install Desktop and its matching private plugin host without preparing any package source checkouts or offline packages. Finish the current turn before installing a package. A successful installation in **Standalone** starts **Local plugins**, which has separate thread history and keeps your new thread draft. In Client mode, installing packages and configuring provider credentials require native owner IPC. WebSocket connections, including Socket fallback, allow catalog browsing and package details only.

Review the publisher, endpoint and permissions of each package before approval. Expand **Package details** to see the package ID and SHA-256 digest. **Copy digest** copies the digest of that package. Native tools can run as the server user. The catalog curator supplies the publisher name. Nuo verifies the catalog and package bytes. Author identity requires separate verification.

Installing, updating or approving a provider returns you to the same search results. **Installed** describes the package. Installation never creates an account or starts browser authorization. If you switched back to **Standalone**, select **Local plugins** to return to the private server.

Desktop checks cached files against the signed length and SHA-256 on every use. Uncached files require a connection. A previously installed local build can have a different digest at the same version. Inspect it in **Marketplace → Manage → Server** before replacing it. Desktop refuses to overwrite such a revision automatically.

**Marketplace → Skills** shows portable SKILL.md packages. Review the full instructions, file list, origin, digest and installation path. Desktop installs into the current local server profile. The CLI offers role, project and shared directories. To remove a managed skill, open it in Local plugins or native Client mode and confirm **Uninstall**. The server preserves local edits and refuses to replace unrelated folders.

**Marketplace → Bundles** lists the Scout (`scout-suite`) and Pre-flight Release Gate (`preflight-suite`) bundles in revision 5. Review every required package and its permissions. The resolver includes each dependency once. **Forget bundle** removes the receipt and keeps members in place. **Marketplace → Workflows** lists independent workflows, including Scout (`scout-monitor`). Installation can include agents and their native dependencies. Configure a workflow separately to grant access or schedule runs.

## Installation storage

Desktop prepares all changed packages in private directories under its
[application cache](../../adr/0009-plugin-staging.md). On Linux the default
is `~/.cache/nuo-desktop`. A sandbox uses its own `cache` directory. If
preparation fails, check the volume, quota and write permissions at the path
shown in the review dialog. Retry after correcting the issue. Keep the signed
catalog and approval records intact.

For an installed tool missing from a new thread, check the server log for
`tool plugin unavailable` or `tool plugin initialize failed`. Local plugins
uses `data/runtime/nuo-server/cache` relative to the Desktop sandbox root,
or `runtime/nuo-server/cache` under the Desktop data directory. This volume
must allow execution. Open a fresh thread after resolving the problem.

## Connections

Open **Connections** in the sidebar, choose **Settings → Providers → Manage connections**, or type `/connections` in a thread. The first connection screen offers installed providers. Choose **Add connection** to pick a provider, or **+** on a provider group to add another account. **Marketplace → Installed → Add connection** opens the same form. Desktop verifies the approved package digest, authentication method and endpoint before sending credentials. Browser authorization starts only when you select **Sign in**.

The connection name identifies an account on the active server. Names are unique across providers, ignoring ASCII case. Creating a connection never replaces an existing key. To rotate credentials, open the exact connection and choose **Change API key** or **Sign in again**. You can rename a connection without entering credentials again. Removal requires confirmation and leaves the provider installed. Model discovery can fail after the server saves a key. Return to the existing connection to correct it or refresh the catalogs.

Choose a model in connection details to set the default for new threads. Ctrl+M on Home lists models by connection. Opening Connections and selecting a default preserve the active thread and draft. Refreshing the main list reads the current server inventory. Refreshing models inside an account asks the server to refresh all connection catalogs. Desktop reads cached, verified listing artwork separately so connection management can open without a registry download.

## Listing icons

Each package can own an icon in its signed file inventory. The Hub can also supply a reviewed listing image. Use a static 128 × 128 RGBA PNG within the Hub size limit. See the [publication guide](https://github.com/runnuo-hub/builder/blob/main/PUBLISHING.md).

Desktop displays catalog entries immediately and fetches an optional `icons.pack` from the same registry in the background. It verifies the signature against the pinned catalog key and checks the exact catalog SHA-256 before using or caching images. Cached packs go through the same checks. A late response from an older catalog is ignored. No listing contacts the provider for artwork.

If a pack is missing or invalid the client can still install packages. It verifies manifest and object digests before using an offline package icon. The UI falls back to a category symbol when artwork is unavailable.

## Build the offline bundle

Use Python 3.11 or newer, a matching `nuo-server` binary and the 20 staged package directories named in [the builder](../../../scripts/build_catalog.py) under `../nuo-ext-*/dist/`. Run from the Desktop checkout. Include the reviewed skill from `../nuo-lib/examples/skills/release-review`. The [entry](../../../scripts/release-review.json) pins its metadata and object hash.

```sh
python3 -B scripts/build_catalog.py --require-pin
export NUO_TEST_CATALOG_DIR="$PWD/target/discover"
export NUO_TEST_CATALOG_SHA256="$(cat src/backend/catalog/bundled.sha256)"
(cd ../nuo-lib && cargo test --locked -p nuo-host --features marketplace,image reviewed_bundle_stages -- --ignored)
```

Pass `--server PATH` to override the workspace debug binary or the fallback on PATH. The builder checks a private copy of every package with `nuo-server plugin check` using a disposable home. It writes `target/discover/catalog.json` and content-addressed `objects/`. Ship both in `$PREFIX/share/nuo-desktop/discover/` alongside `$PREFIX/bin/nuo-desktop`. The development fallback is `target/discover`.

The [compiled pin](../../../src/backend/catalog/bundled.sha256) binds the reviewed Linux x86-64 bundle, including native executables. For another target or a changed package set, review the source, binaries and permissions first. Build into a separate directory with `--out DIR` and compare its SHA-256 with the reviewed release record. Update the pin through code review or provide the independently verified lowercase digest as `NUO_BUNDLED_CATALOG_SHA256` when compiling. The builder never updates that pin. Offline revision 1 has no time limit.

## Verify the new user experience

Build the matching server from its checkout to apply its own local dependency pins. Use a disposable profile for a first-run check. Reuse that same directory to confirm that the selected model survives a restart.

```sh
(cd ../nuo-server-local && cargo build --locked --bin nuo-server)
python3 -B scripts/build_catalog.py --require-pin
cargo test --locked --bin nuo-desktop -- backend::companion backend::discover --include-ignored --skip signed_https_release --skip pinned_schema3 --skip portable_skill_and_workflow_bundle --test-threads=1
profile=$(mktemp -d)
cargo run --locked -- --sandbox-dir "$profile"
# Verify the installed layout using just the two debug binaries above.
PREFIX="$profile/install" ./scripts/dev/build-and-install.sh --debug --no-build --with-plugins
"$profile/install/bin/nuo-desktop" --sandbox-dir "$profile"
```

The integration tests exercise the real package host, a loopback model endpoint and a simulated login peer. They require no vendor credentials. For a manual check, type an unsent draft on Home, then choose **Browse packages → Providers**. Search for `commandcode-goat` and press Enter. Verify the endpoint and permissions, then approve installation. Check that the filtered list shows **Installed** and **Add connection** without asking for credentials. Return to Home and verify that your draft is intact. Reopen **Marketplace → Installed**, choose **Add connection**, and dismiss the form without entering a key. Open **Connections** and select **Command Code GOAT** directly. Confirm the name is editable and the key field is empty. Confirm that the provider remains installed. Repeat with a browser provider and check that no login link appears until you choose **Sign in**. For developer tools, choose **Marketplace → Agents → Software Developer** and check the four packages for a clean installation of Software Developer 0.0.2 (agent, Filesystem, Shell and Web). The legacy `code-query` extension was retired in Nuo Hub revision 4; older signed revisions remain verifiable through their retained content-addressed objects, and an agent update leaves existing tool installations intact.

On Linux, `./scripts/dev/build-and-install.sh --with-plugins` packages the private host at `$PREFIX/libexec/nuo-desktop/nuo-server`. The host uses the Desktop data directory, a separate workspace and native IPC. The window owns its lifetime. An existing server remains independent. Uninstalling the binaries leaves the private profile and credentials intact.

Desktop checks changed downloads before installing the first package. Each native change compares the previous state under the lifecycle lock. If a later package fails, completed dependencies remain installed. Refresh and review the remaining steps before retrying.

## Check a candidate before signing

For a reviewed offline candidate containing all six package kinds, use the
same installation and restart checks with the test-only offline store.
Provide the path and independently verified pin for an offline revision 1
index with no expiry. This test does not exercise HTTPS or signing.

```sh
NUO_TEST_CATALOG_DIR="$reviewed_directory" NUO_TEST_CATALOG_SHA256="$reviewed_pin" \
  cargo test --locked --bin nuo-desktop pinned_schema3_candidate_installs_into_an_empty_profile \
  -- --ignored --nocapture --test-threads=1
```

## Check the public release

After reviewing the release, run the following test with its revision number. It verifies the signed listing images, downloads and installs all packages into a disposable profile, checks each installed revision, confirms the connection list is still empty, and restarts the private host to verify persistence. The test requires internet access and the matching debug server. It never submits provider credentials.

```sh
NUO_TEST_PUBLIC_REGISTRY=5 cargo test --locked --bin nuo-desktop \
  signed_https_release_installs_into_an_empty_profile -- --ignored --nocapture --test-threads=1
```

## Configure a distribution

The [registry repository](https://github.com/runnuo-hub/registry) documents review and signing for schema 3. Keep signing keys outside the source tree and distribution directory. For a private registry compile with both `NUO_CATALOG_URL` and `NUO_CATALOG_PUBLIC_KEY`. Set the URL to the HTTPS directory for the target ending in a slash. Encode the 32 public key bytes in lowercase hex. For offline builds use `NUO_CATALOG_URL=disabled` without the key.

```sh
python3 -B scripts/build_catalog.py --out target/catalog-release \
  --version 2 --days 14 --sign-key "$EXTERNAL_ED25519_KEY"
```

Publish the generated `objects/`, `catalog.json` and detached `catalog.sig` together. Increase the integer revision for every change, including renewed expiry. Refresh verifies the exact index bytes and accepts a lifetime of at most 90 days. HTTPS redirects are disabled. Only tests accept literal loopback HTTP.

Desktop saves the signed index before atomically advancing a separate revision and digest record in Desktop state. The cache and revision record follow the pinned signing key across changes of origin. Desktop rechecks the signature and expiry before using a cached index. Older revisions and conflicting versions are refused. Missing or expired cached data requires a refresh. This protection assumes the user's local state remains intact. On install, Desktop rechecks the reviewed entry, per-file SHA-256 and server package digest before handing a private temporary directory to the owner service. The index is limited to 512 KiB and 256 entries. Each package is limited to 64 MiB. Only known manifest and asset paths are accepted. Schema 3 separates native package dependencies from typed bundle membership.
