# wow-ui-sim Dockerfile
#
# Build: docker build -t ghcr.io/bondiano/wow-ui-sim .
# Usage: docker run --rm -v ./MyAddon:/app/Interface/AddOns/MyAddon ghcr.io/bondiano/wow-ui-sim run-tests MyAddon

# =============================================================================
# Build Stage
# =============================================================================
ARG WOW_UI_SIM_PROFILE=wowforever
FROM rust:bookworm AS builder
ARG WOW_UI_SIM_PROFILE

# Install system build dependencies:
# - git: needed by some build scripts
# - pkg-config + cmake: required by C-backed Rust crates (mlua vendored Lua, wgpu)
RUN apt-get update && apt-get install -y --no-install-recommends \
    clang \
    mold \
    git \
    pkg-config \
    python3 \
    cmake \
    libicu-dev \
    libudev-dev \
    fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /build

# Copy dependency manifests first so Docker can cache the dep-fetch layer.
# iced-wgpu-patched/ is a [patch.crates-io] override and must be present
# before `cargo fetch` or any build step.
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
# Published binaries use the portable CI config, never local target-cpu=native.
COPY .cargo/config.ci.toml .cargo/config.toml
COPY iced-wgpu-patched/ iced-wgpu-patched/
COPY iced-dynamic/ iced-dynamic/
COPY xtask/ xtask/
# Cargo resolves all workspace/path dependencies even for binary-only builds.
# Keep every local crate in the cached fetch layer as the workspace grows.
COPY crates/ crates/

# Cargo validates explicitly declared targets before fetching dependencies.
# Derive empty sources from the manifest so adding targets cannot stale a list.
COPY scripts/docker-stub-cargo-targets.sh /tmp/docker-stub-cargo-targets.sh
RUN sh /tmp/docker-stub-cargo-targets.sh /build/Cargo.toml && cargo fetch --locked

# Copy the full source tree and build the simulator binary.
# Enable the selected profile and GUI rendering without sound.
COPY build.rs ./
# Retail selects retail-12-1-5, including the native ICU build/runtime dependency.
COPY build/ build/
COPY native/ native/
COPY data/ data/
COPY scripts/stage-forever-ui.py scripts/
# Overwrite every binary stub with real sources. Test/example/bench stubs are
# manifest-only inputs: the binary-only build below never compiles them.
COPY src/ src/
ARG WOW_UI_SIM_RELEASE_VERSION
# Stage the selected profile’s original UI so the published image starts offline.
RUN mkdir -p /spell-bundle /cli-bundle /rarity-bundle /blizzard-ui-bundle \
    && case "$WOW_UI_SIM_PROFILE" in \
        retail) cargo build --release --bin wow-sim --bin wow-cli --no-default-features --features client-retail,gui,tools --locked \
            && mkdir -p /rarity-bundle/retail \
            && /build/target/release/wow-cli casc sync-dungeon-score-rarity --output /rarity-bundle/retail/rarity.json \
            && /build/target/release/wow-cli casc sync-blizzard-ui \
            && cp -a /root/.cache/wow-ui-sim/blizzard-ui/retail/AddOns/. /blizzard-ui-bundle/ ;; \
        wowforever) cargo build --release --bin wow-sim --bin wow-cli --no-default-features --features client-wowforever,gui,tools --locked \
            && /build/target/release/wow-cli casc sync-forever-spells --source cdn --output /spell-bundle/spells.json \
            && python3 scripts/stage-forever-ui.py /blizzard-ui-bundle \
            && cp /build/target/release/wow-cli /cli-bundle/wow-cli ;; \
        *) echo "Unsupported profile: $WOW_UI_SIM_PROFILE" >&2; exit 1 ;; \
    esac \
    && strip /build/target/release/wow-sim \
    && mkdir /icu-runtime \
    && cp -L /usr/lib/x86_64-linux-gnu/libicui18n.so.72 \
             /usr/lib/x86_64-linux-gnu/libicuuc.so.72 \
             /usr/lib/x86_64-linux-gnu/libicudata.so.72 /icu-runtime/

# =============================================================================
# Runtime Stage
# =============================================================================
FROM debian:bookworm-slim
ARG WOW_UI_SIM_PROFILE

RUN apt-get update && apt-get install -y --no-install-recommends \
    libvulkan1 mesa-vulkan-drivers ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Copy stripped binary from build stage.
COPY --from=builder /build/target/release/wow-sim /app/wow-sim
COPY --from=builder /cli-bundle/ /app/

# Debian 12 ICU code and data libraries, from the same builder package set.
COPY --from=builder /icu-runtime/ /usr/lib/x86_64-linux-gnu/

# Copy data directories from the build context.
# These are read at runtime and are NOT compiled into the binary.
#
# BlizzardUI: Blizzard's base UI Lua/XML, placed in the cache path the
# simulator checks. The .wow-ui-sim-blizzard-ui-complete marker is
# created in the builder stage and tells the runtime the cache
# is ready, skipping the CASC sync attempt.
COPY --from=builder /blizzard-ui-bundle/ /root/.cache/wow-ui-sim/blizzard-ui/${WOW_UI_SIM_PROFILE}/AddOns/
COPY --from=builder /spell-bundle/ /app/spells/wowforever/
COPY --from=builder /rarity-bundle/ /app/dungeon-score-rarity/

# Ship the same simulator addons as the desktop packages.
COPY Interface/AddOns/Admin/ /app/Interface/AddOns/Admin/
COPY Interface/AddOns/SimCommands/ /app/Interface/AddOns/SimCommands/
COPY Interface/AddOns/TestFramework/ /app/Interface/AddOns/TestFramework/

# DejaVu fonts for text shaping fallback when CASC is unavailable.
# fontdb::load_system_fonts() picks these up from the standard path.
COPY --from=builder /usr/share/fonts/truetype/dejavu/ /usr/share/fonts/truetype/dejavu/

# Skip SavedVariables loading — no WTF directory is available in the image.
ENV WOW_SIM_NO_SAVED_VARS=1 \
    WOW_SIM_SOFTWARE_RENDER=1

ENTRYPOINT ["/app/wow-sim"]
