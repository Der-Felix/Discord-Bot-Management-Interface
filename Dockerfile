FROM rust:1-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends cmake && rm -rf /var/lib/apt/lists/*
ENV CMAKE_POLICY_VERSION_MINIMUM=3.5
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY web web
RUN cargo build --release --locked

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl ffmpeg espeak-ng fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --user-group --home-dir /data botdeck \
    && install -d -o botdeck -g botdeck -m 700 /data \
    && install -d /opt/botdeck
COPY deploy/update-yt-dlp.sh /opt/botdeck/
RUN sh /opt/botdeck/update-yt-dlp.sh /opt/botdeck
COPY --from=build /src/target/release/bot-manager /opt/botdeck/botdeck
USER botdeck
WORKDIR /data
VOLUME /data
ENV HOME=/data BOTDECK_STATE=/data/botdeck.json BOTDECK_MUSIC_DIR=/data/music
CMD ["/opt/botdeck/botdeck"]
