FROM rust:1-bookworm AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY src src
RUN cargo build --locked --release

FROM debian:bookworm-slim
COPY --from=build /app/target/release/barbora-mcp /usr/local/bin/
USER 65532:65532
ENV BARBORA_BIND=0.0.0.0:8080
EXPOSE 8080
ENTRYPOINT ["barbora-mcp"]
CMD ["serve"]
