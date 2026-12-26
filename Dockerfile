# Both stages are Debian 13: change them together.
FROM rust:1-trixie AS build
WORKDIR /src
# The Rust version of this repository, which can be newer than the one in the image.
COPY rust-toolchain.toml .
RUN rustup toolchain install
COPY . .
RUN cargo build --release --locked -p silicon-organizations-server --bin organizations-api && install -D target/release/organizations-api /out/server

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=build /out/server /server
# Not production: only a deploy that says so may reach live services.
ENV ORGANIZATIONS_BIND=0.0.0.0:8080 ORGANIZATIONS_ENVIRONMENT=practice
EXPOSE 8080
ENTRYPOINT ["/server"]
