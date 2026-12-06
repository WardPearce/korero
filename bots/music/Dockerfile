# syntax=docker/dockerfile:1
# Kōrero YouTube music bot. Debian (glibc) rather than Alpine: @roamhq/wrtc ships glibc-only native binaries (glibc ≥ 2.34).
ARG NODE_IMAGE=node:24-trixie-slim
ARG DENO_VERSION=2.9.8

FROM denoland/deno:bin-${DENO_VERSION} AS deno

FROM ${NODE_IMAGE} AS build
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY tsconfig.json ./
COPY src ./src
RUN npm run build && npm prune --omit=dev

FROM ${NODE_IMAGE}
# yt-dlp and yt-dlp-ejs are pinned together; bump YTDLP_VERSION and rebuild to update both (see README).
ARG YTDLP_VERSION=2026.12.06
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates ffmpeg python3 python3-venv tini \
 && rm -rf /var/lib/apt/lists/* \
 && python3 -m venv /opt/yt-dlp \
 && /opt/yt-dlp/bin/pip install --no-cache-dir "yt-dlp[default]==${YTDLP_VERSION}" \
 && mkdir -p /data && chown node:node /data
COPY --from=deno /deno /usr/local/bin/deno
WORKDIR /app
COPY --from=build --chown=root:root /app/package.json ./
COPY --from=build --chown=root:root /app/node_modules ./node_modules
COPY --from=build --chown=root:root /app/dist ./dist
COPY LICENSE THIRD_PARTY_NOTICES.md ./
ENV NODE_ENV=production \
    BOT_DATA_DIR=/data \
    YTDLP_BIN=/opt/yt-dlp/bin/yt-dlp \
    DENO_BIN=/usr/local/bin/deno \
    FFMPEG_BIN=/usr/bin/ffmpeg \
    FFPROBE_BIN=/usr/bin/ffprobe \
    XDG_CACHE_HOME=/data/cache \
    DENO_DIR=/data/cache/deno
USER node
VOLUME ["/data"]
# tini reaps the helper processes yt-dlp starts (Deno, FFmpeg) and forwards signals.
ENTRYPOINT ["/usr/bin/tini", "--"]
CMD ["node", "dist/index.js"]
