# Desktop extension catalog

Open **Extensions** in the sidebar or press Ctrl+Shift+X. On Home, choose **Browse extensions** beside the workspace picker. When the sidebar is hidden, the title bar has an Extensions button. Browsing preserves the current thread and draft.

Search by name, ID, description, publisher or endpoint. Ctrl+F selects the search text. Narrow the results by category or choose **Installed** to see installed catalog packages. If a search has one available result, Enter opens it. Esc returns from review to the results. In the catalog, Esc clears the search first and returns to the workspace when the search is empty. The back arrow preserves your search and category for the next visit.

On Linux x86-64, Desktop connects to [Nuo Hub](https://runnuo-hub.github.io/registry/) using the HTTPS origin and Ed25519 public key pinned in [online.rs](../../../src/backend/catalog/online.rs). Revision 3 includes 11 providers, 5 native tools, 3 agents, one workflow and 2 composite extensions. Choose **Refresh catalog** for a newer signed catalog. Desktop checks for a valid cached catalog first and allows six seconds for the initial network request. If the first request fails, it can use the reviewed offline bundle. After accepting a signed revision, Desktop requires a valid signed catalog even when offline.

Use `./scripts/dev/build-and-install.sh --online-only` to install Desktop and its matching private plugin host without preparing any extension checkouts or offline packages. Finish the current turn before installing an extension. A successful installation in **Standalone** starts **Local plugins**, which has separate thread history and keeps your new thread draft. In Client mode, installing packages and configuring provider credentials require native owner IPC. WebSocket connections, including Socket fallback, allow catalog browsing and package details only.

Review the publisher, endpoint and permissions of each package before approval. Expand **Package details** to see the package ID and SHA-256 digest. **Copy digest** copies the digest of that package. Native tools can run as the server user. The catalog curator supplies the publisher name. Nuo verifies the catalog and package bytes. Author identity requires separate verification.

Installing, updating or approving a provider returns you to the same search results. **Installed** describes the package. Installation never creates an account or starts browser authorization. If you switched back to **Standalone**, select **Local plugins** to return to the private server.

Desktop checks cached files against the signed length and SHA-256 on every use. Uncached files require a connection. A previously installed local build can have a different digest at the same version. Inspect it in **Extensions → Manage → Server** before replacing it. Desktop refuses to overwrite such a revision automatically.

**Extensions → Workflows** also lists composite extensions. Install their required tools separately in **Tools**. Installation stages the reviewed revision. Under **Manage**, use **Server** to activate members and **Workflows** to configure access and choose when to run them.

## Connections

Open **Connections** in the sidebar, choose **Settings → Providers → Manage connections**, or type `/connections` in a thread. The first connection screen offers installed providers. Choose **Add connection** to pick a provider, or **+** on a provider group to add another account. **Extensions → Installed → Add connection** opens the same form. Desktop verifies the approved package digest, authentication method and endpoint before sending credentials. Browser authorization starts only when you select **Sign in**.

The connection name identifies an account on the active server. Names are unique across providers, ignoring ASCII case. Creating a connection never replaces an existing key. To rotate credentials, open the exact connection and choose **Change API key** or **Sign in again**. You can rename a connection without entering credentials again. Removal requires confirmation and leaves the extension installed. Model discovery can fail after the server saves a key. Return to the existing connection to correct it or refresh the catalogs.

Choose a model in connection details to set the default for new threads. Ctrl+M on Home lists models by connection. Opening Connections and selecting a default preserve the active thread and draft. Refreshing the main list reads the current server inventory. Refreshing models inside an account asks the server to refresh all connection catalogs. Desktop reads cached, verified listing artwork separately so connection management can open without a registry download.

## Listing icons

Each distribution can supply a static 128 × 128 `icon.png` in its own repository. Declare `icon = "icon.png"` in `metainfo.toml`. Follow the [extension icon contract](https://github.com/runnuo/nuo-lib/blob/main/docs/reference/extension-metadata.md#extension-icons) and the [Nuo Hub submission guide](https://github.com/runnuo-hub/hub#listing-icon) for image constraints and attribution. Artwork changes require a reviewed catalog revision. The installed package and Desktop executable can stay unchanged.

Desktop displays catalog entries immediately and fetches an optional `icons.pack` from the same registry in the background. It verifies the signature against the pinned catalog key and checks the exact catalog SHA-256 before using or caching images. Cached packs go through the same checks. A late response from an older catalog is ignored. No listing contacts the provider for artwork.

If a pack is missing or invalid, category symbols remain available and installation still works. For an offline package, the [loader](../../../src/backend/catalog/artwork.rs) verifies the pinned manifest and its `icon = "icon.png"` declaration, then checks the file size, SHA-256 and image format. Only package images meeting the listing format are rendered. The [runtime texture cache](../../../src/ui/listing_images.rs) is separate from Desktop’s built-in workbench controls.

## Build the offline bundle

Use Python 3.11 or newer, a matching `nuo-server` binary and the 19 staged package directories named in [the builder](../../../scripts/build_catalog.py) under `../nuo-ext-*/dist/`. Run from the Desktop checkout.

```sh
python3 -B scripts/build_catalog.py --require-pin
cargo test --locked --bin nuo-desktop backend::catalog -- --include-ignored
```

Pass `--server PATH` to override the workspace debug binary or the fallback on PATH. The builder checks a private copy of every package with `nuo-server plugin check` using a disposable home. It writes `target/discover/catalog.json` and content-addressed `objects/`. Ship both in `$PREFIX/share/nuo-desktop/discover/` alongside `$PREFIX/bin/nuo-desktop`. The development fallback is `target/discover`.

The [compiled pin](../../../src/backend/catalog/bundled.sha256) binds the reviewed Linux x86-64 bundle, including native executables. For another target or a changed package set, review the source, binaries and permissions first. Build into a separate directory with `--out DIR` and compare its SHA-256 with the reviewed release record. Update the pin through code review or provide the independently verified lowercase digest as `NUO_BUNDLED_CATALOG_SHA256` when compiling. The builder never updates that pin. Offline revision 1 has no time limit.

## Verify the new user experience

Build the matching server from its checkout to apply its own local dependency pins. Use a disposable profile for a first-run check. Reuse that same directory to confirm that the selected model survives a restart.

```sh
(cd ../nuo-server && cargo build --locked --bin nuo-server)
python3 -B scripts/build_catalog.py --require-pin
cargo test --locked --bin nuo-desktop -- backend::catalog backend::companion backend::discover --include-ignored --skip signed_https_release --test-threads=1
profile=$(mktemp -d)
cargo run --locked -- --sandbox-dir "$profile"
# Verify the installed layout using just the two debug binaries above.
PREFIX="$profile/install" ./scripts/dev/build-and-install.sh --debug --no-build --with-plugins
"$profile/install/bin/nuo-desktop" --sandbox-dir "$profile"
```

The integration tests exercise the real package host, a loopback model endpoint and a simulated login peer. They require no vendor credentials. For a manual check, type an unsent draft on Home, then choose **Browse extensions → Providers**. Search for `commandcode-goat` and press Enter. Verify the endpoint and permissions, then approve installation. Check that the filtered list shows **Installed** and **Add connection** without asking for credentials. Return to Home and verify that your draft is intact. Reopen **Extensions → Installed**, choose **Add connection**, and dismiss the form without entering a key. Open **Connections** and select **Command Code GOAT** directly. Confirm the name is editable and the key field is empty. Confirm that the provider remains installed. Repeat with a browser provider and check that no login link appears until you choose **Sign in**. For developer tools, choose **Extensions → Scenarios → Development** and examine all five packages before approval.

On Linux, `./scripts/dev/build-and-install.sh --with-plugins` packages the private host at `$PREFIX/libexec/nuo-desktop/nuo-server`. The host uses the Desktop data directory, a separate workspace and native IPC. The window owns its lifetime. An existing server remains independent. Uninstalling the binaries leaves the private profile and credentials intact.

Desktop stages and checks every package before installing the first one. Each install and approval is a separate operation on the server. If later operations fail, reopen **Extensions → Installed** to inspect which packages succeeded. Conflicting revisions, revoked approvals and distribution-owned packages require review in **Extensions → Manage → Server**.

## Check the public release

After reviewing the release, run the following test with its revision number. It verifies the signed listing images, downloads and installs all packages into a disposable profile, checks each installed revision, confirms the connection list is still empty, and restarts the private host to verify persistence. The test requires internet access and the matching debug server. It never submits provider credentials.

```sh
NUO_TEST_PUBLIC_REGISTRY=3 cargo test --locked --bin nuo-desktop \
  signed_https_release_installs_into_an_empty_profile -- --ignored --nocapture --test-threads=1
```

## Configure a distribution

The [registry repository](https://github.com/runnuo-hub/registry) contains the release procedure for schema 2. To build an offline distribution, set `NUO_CATALOG_URL=disabled` at compile time and leave `NUO_CATALOG_PUBLIC_KEY` unset. To use a private registry, compile Desktop with both `NUO_CATALOG_URL` (the HTTPS directory ending in `/` for this OS and CPU) and `NUO_CATALOG_PUBLIC_KEY` (32 raw Ed25519 public-key bytes in lowercase hex). Keep the signing key outside the workspace and publication directory. For a schema 1 private release, use OpenSSL 3 and the reviewed offline inputs.

```sh
python3 -B scripts/build_catalog.py --out target/catalog-release \
  --version 2 --days 14 --sign-key "$EXTERNAL_ED25519_KEY"
```

Publish the generated `objects/`, `catalog.json` and detached `catalog.sig` together. Increase the integer revision for every change, including renewed expiry. Refresh verifies the exact index bytes and accepts a lifetime of at most 90 days. HTTPS redirects are disabled. Only tests accept literal loopback HTTP.

Desktop saves the signed index before atomically advancing a separate revision and digest record in Desktop state. The cache and revision record follow the pinned signing key across changes of origin. Desktop rechecks the signature and expiry before using a cached index. Older revisions and conflicting versions are refused. Missing or expired cached data requires a refresh. This protection assumes the user's local state remains intact. On install, Desktop rechecks the reviewed entry, per-file SHA-256 and server package digest before handing a private temporary directory to the owner service. The index is limited to 512 KiB and 256 entries. Each package is limited to 64 MiB. Only known manifest and asset paths are accepted. Schema 2 adds workflow and extension members.
