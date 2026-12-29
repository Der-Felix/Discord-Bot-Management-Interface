# Woher das fertige Programm kommt: aus dem Bau hier oder aus einem früheren Image.
# So lassen sich yt-dlp und Debian auffrischen, ohne das Programm neu zu bauen.
ARG PROGRAM=build

FROM rust:1-trixie AS build
RUN apt-get update && apt-get install -y --no-install-recommends cmake && rm -rf /var/lib/apt/lists/*
ENV CMAKE_POLICY_VERSION_MINIMUM=3.5
WORKDIR /src
COPY Cargo.toml Cargo.lock CHANGELOG.md ./
COPY vendor vendor
COPY crates crates
COPY src src
COPY web web
RUN cargo build --release --locked && install -D target/release/bot-manager /opt/discord-bmi/discord-bmi

FROM ${PROGRAM} AS program

FROM debian:trixie-slim
LABEL org.opencontainers.image.title="Discord Bot Management Interface" \
      org.opencontainers.image.source="https://github.com/Der-Felix/Discord-Bot-Management-Interface"
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl ffmpeg espeak-ng fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --user-group --home-dir /data discord-bmi \
    && install -d -o discord-bmi -g discord-bmi -m 700 /data \
    && install -d /opt/discord-bmi
COPY deploy/update-yt-dlp.sh /opt/discord-bmi/
RUN sh /opt/discord-bmi/update-yt-dlp.sh /opt/discord-bmi
COPY --from=program /opt/discord-bmi/discord-bmi /opt/discord-bmi/discord-bmi
USER discord-bmi
WORKDIR /data
VOLUME /data
ENV HOME=/data DISCORD_BMI_SETUP=docker DISCORD_BMI_STATE=/data/discord-bmi.db DISCORD_BMI_MUSIC_DIR=/data/music
CMD ["/opt/discord-bmi/discord-bmi"]
