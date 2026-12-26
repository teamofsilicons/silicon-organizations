FROM rust:1.98-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p silicon-organizations-server --bin organizations-api && install -D target/release/organizations-api /out/server

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /out/server /server
# Not production: only a deploy that says so may reach live services.
ENV ORGANIZATIONS_BIND=0.0.0.0:8080 ORGANIZATIONS_ENVIRONMENT=practice
EXPOSE 8080
ENTRYPOINT ["/server"]
