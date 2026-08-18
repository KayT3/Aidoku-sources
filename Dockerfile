# Builds every source into a .aix package, collects them into a source list,
# and serves the result the same way the GitHub Pages deployment does.
# Works on the classic builder, so no BuildKit flags are needed.

FROM rust:1-slim-bookworm AS build

# git is needed for the aidoku dependency, which every source pulls from git
RUN apt-get update \
	&& apt-get install -y --no-install-recommends git ca-certificates \
	&& rm -rf /var/lib/apt/lists/*
RUN rustup target add wasm32-unknown-unknown
RUN cargo install --git https://github.com/Aidoku/aidoku-rs aidoku-cli

WORKDIR /src

# space separated source ids (e.g. "en.omegascans en.novelfire"), empty for all
ARG SOURCES=""
ARG LIST_NAME="Aidoku Local Sources"
ENV SOURCES=$SOURCES
ENV LIST_NAME=$LIST_NAME

# one shared target directory so the aidoku crate and friends are compiled once
# for all sources instead of once each. The cli looks up to three directories
# above a source for it, so /src/target is found from /src/sources/<id>.
ENV CARGO_TARGET_DIR=/src/target

COPY . .
RUN sh docker/build-sources.sh

FROM nginx:alpine
COPY --from=build /out /usr/share/nginx/html
COPY docker/nginx.conf /etc/nginx/conf.d/default.conf
