FROM node:22-bookworm-slim AS web-builder
WORKDIR /app
RUN corepack enable && corepack prepare pnpm@11.25.0 --activate
COPY package.json pnpm-lock.yaml pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY index.html vite.config.ts tsconfig.json vitest.config.ts ./
COPY src ./src
COPY public ./public
RUN pnpm build

FROM rust:1.97-slim-bookworm AS api-builder
WORKDIR /app
COPY backend ./backend
RUN cargo build --locked --release --manifest-path backend/Cargo.toml

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home --shell /usr/sbin/nologin aegisbank
WORKDIR /app
COPY --from=api-builder /app/backend/target/release/aegisbank-backend /app/aegisbank-backend
COPY --from=web-builder /app/dist /app/dist
RUN chown -R aegisbank:aegisbank /app
USER aegisbank
ENV PORT=3000
EXPOSE 3000
ENTRYPOINT ["/app/aegisbank-backend"]
