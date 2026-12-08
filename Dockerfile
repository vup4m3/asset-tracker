# ---- 建置 ----
# SQL 由 sqlx 在編譯期檢查，使用 repo 中的 .sqlx/ 離線資料，不需要資料庫。
FROM rust:1.100-slim-bookworm AS build
WORKDIR /src
ENV SQLX_OFFLINE=true
COPY Cargo.toml Cargo.lock ./
COPY .sqlx ./.sqlx
COPY migrations ./migrations
COPY src ./src
COPY templates ./templates
COPY static ./static
RUN cargo build --release --locked \
    && cp target/release/asset-tracker /usr/local/bin/asset-tracker

# ---- 執行 ----
# 模板、靜態檔、migration 都已嵌入執行檔；SQLite 為靜態連結（bundled）。
FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --home-dir /data --shell /usr/sbin/nologin app \
    && mkdir -p /data && chown app:app /data
COPY --from=build /usr/local/bin/asset-tracker /usr/local/bin/asset-tracker
USER app
WORKDIR /data
# 容器內需監聽所有介面；對外只開放到哪個位址，由 `docker run -p` / compose 的 ports 決定。
ENV DATABASE_URL=sqlite:/data/asset.db \
    LISTEN_ADDR=0.0.0.0:3000
VOLUME ["/data"]
EXPOSE 3000
ENTRYPOINT ["/usr/local/bin/asset-tracker"]
