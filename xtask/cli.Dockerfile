# The `veg` command for every computer a newcomer may use, from one Linux host.
# zig links the macOS one without an Apple SDK, because veg needs only libSystem.
FROM rust:1.98.0-slim-trixie@sha256:17d1ba895198f9934c6314ec5346a0d5115372f3243390c3d731e242f35c2f27 AS build
RUN apt-get update && apt-get install -y --no-install-recommends python3-pip \
    && printf '%s\n' \
        'ziglang==0.15.2 --hash=sha256:806316453d1ede7174ed3fefb8e5348154629089c3bb5fe812dfd0e172fac130' \
        'cargo-zigbuild==0.21.4 --hash=sha256:44227e23872f5d490cbd0a105ced9547035d924389990856a13e016a71b35edf' \
        > /tmp/tools.txt \
    && pip install --break-system-packages --no-cache-dir --require-hashes -r /tmp/tools.txt \
    && rustup target add x86_64-unknown-linux-musl aarch64-apple-darwin
WORKDIR /src
COPY . .
# `veg update --self` refuses releases that are older than this.
ARG VEG_COMMITTED
RUN cargo zigbuild --locked --release -p veg-cli \
    --target x86_64-unknown-linux-musl --target aarch64-apple-darwin

FROM scratch
COPY --from=build /src/target/x86_64-unknown-linux-musl/release/veg /veg-x86_64-unknown-linux-musl
COPY --from=build /src/target/aarch64-apple-darwin/release/veg /veg-aarch64-apple-darwin
