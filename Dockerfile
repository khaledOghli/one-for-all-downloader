FROM node:24-slim AS ui
WORKDIR /ui
COPY ui/package*.json ./
RUN npm ci
COPY ui ./
RUN npm run build

FROM rust:1.94-slim AS build
RUN apt-get update && apt-get install -y --no-install-recommends build-essential cmake && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
# The desktop app needs system libraries the server does not.
RUN sed -i 's/, "crates\/desktop"//' Cargo.toml
COPY --from=ui /ui/dist ui/dist
RUN cargo build --release -p ofa-server

FROM debian:trixie-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates ffmpeg pipx nodejs \
  && rm -rf /var/lib/apt/lists/* \
  && PIPX_HOME=/opt/pipx PIPX_BIN_DIR=/usr/local/bin pipx install 'yt-dlp[default,curl-cffi]' \
  && PIPX_HOME=/opt/pipx PIPX_BIN_DIR=/usr/local/bin pipx install gallery-dl \
  && useradd --system --uid 10001 ofa && install -d -o ofa /data
COPY --from=build /src/target/release/ofa /usr/local/bin/ofa
USER ofa
ENV OFA_DATA_DIR=/data OFA_PUBLIC=true
EXPOSE 4870
VOLUME /data
ENTRYPOINT ["ofa", "serve"]
