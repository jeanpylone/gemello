# Multi-stage build of a static gemello binary (UI embedded).
# Build from the repository root:
#   docker build -f deploy/docker/Dockerfile -t gemello .

FROM node:24-alpine AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY --from=web /src/web/build web/build
RUN cargo build --release --locked -p gemello

FROM alpine:3
RUN adduser -D -u 1000 gemello
COPY --from=build /src/target/release/gemello /usr/local/bin/gemello
USER gemello
VOLUME ["/data"]
ENV GEMELLO_DATA=/data
# 7460: hub (web UI + API), 7461: agent (gRPC)
EXPOSE 7460 7461
ENTRYPOINT ["gemello"]
CMD ["serve", "--bind", "0.0.0.0:7460"]
