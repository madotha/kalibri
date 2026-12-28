# syntax=docker/dockerfile:1
# The backup image: the install's PostgreSQL image (same tag and digest as `db` in
# deploy/compose.yaml, so pg_dump matches the server; a weekly rebuild may take a newer
# digest of the same tag) plus `age` and the backup script.
# Build from the repository root:
#   docker build -f deploy/docker/backup.Dockerfile deploy/docker   (or `./dev image`)
# The build context is deploy/docker: the image needs nothing else of the repository.

# Base of the image. The weekly rebuild (.github/workflows/rebuild.yml) passes the newest
# digest of the same tag, so security updates of the base arrive without a new release.
ARG BACKUP_BASE=postgres:18.7-alpine@sha256:8b91ad9fee480dd9c050dd82285299bd6922db2a7cf19afb00fdb936ec561ce5

# --- Stage 1: age, a pinned release, checked against its SHA-256 ----------------
# The official release archive of github.com/FiloSottile/age for the build's
# architecture. The sums were taken from the release (and its GitHub asset digests);
# a changed archive fails the build. Update version and sums together, on purpose.
FROM curlimages/curl:8.24.0@sha256:7e4453d5b75226300a567e6b7b865d8c0da503d1550bbf5cd57849d69c8d9d4c AS age
ARG TARGETARCH
ARG AGE_VERSION=v1.4.0
ARG AGE_SHA256_AMD64=63d2f666efd5456eff86c956449ecb322f2b6eb6c5a5af4714ebb318650867cd
ARG AGE_SHA256_ARM64=2d6f8a8c3eb30f365103993601a71fce71e57eeccf6a4c43c42192f899eab436
WORKDIR /tmp/age
RUN set -eu; \
    case "$TARGETARCH" in \
      amd64) sum="$AGE_SHA256_AMD64" ;; \
      arm64) sum="$AGE_SHA256_ARM64" ;; \
      *) echo "no age release pinned for $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    curl -fsSL --proto '=https' -o age.tar.gz \
      "https://github.com/FiloSottile/age/releases/download/$AGE_VERSION/age-$AGE_VERSION-linux-$TARGETARCH.tar.gz"; \
    echo "$sum  age.tar.gz" | sha256sum -c -; \
    tar -xzf age.tar.gz; \
    ./age/age --version

# --- Stage 2: the image -----------------------------------------------------------
FROM ${BACKUP_BASE}

LABEL org.opencontainers.image.title="Kalibri backup" \
      org.opencontainers.image.description="Nightly PostgreSQL dumps of a Kalibri install, encrypted with age" \
      org.opencontainers.image.source="https://github.com/madotha/kalibri" \
      org.opencontainers.image.licenses="AGPL-3.0-or-later"

COPY --from=age --chmod=0755 /tmp/age/age/age /tmp/age/age/age-keygen /usr/local/bin/
COPY --chmod=0755 backup.sh /usr/local/bin/kalibri-backup

# The image's own `postgres` user (70). compose.yaml sets it too; `init` runs this image
# as root to make the key pair.
USER 70:70
WORKDIR /backup
ENTRYPOINT ["/usr/local/bin/kalibri-backup"]
CMD ["run"]
