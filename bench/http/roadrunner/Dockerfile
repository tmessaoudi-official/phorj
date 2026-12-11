# RoadRunner (../php/worker-roadrunner.php): the rr binary in front of WORKERS PHP 8.5 worker processes, each
# booted once. PHP 8.5, not 8.6: the C protobuf extension's newest release (5.36.2) does not build on 8.6
# (`zval_dtor` is gone there), and without it RoadRunner falls back to the pure-PHP decoder, no longer its tuned form. A tuned deployment's settings: the C protobuf extension (RoadRunner's HTTP payload is protobuf; the
# pure-PHP library is the slow fallback), OPcache + JIT from ../php/bench.ini, the non-PSR-7 HttpWorker, an
# authoritative classmap. Versions: the rr image tag, PROTOBUF_* below, and composer.lock.
FROM ghcr.io/roadrunner-server/roadrunner:2025.1.15 AS rr
FROM composer:2 AS composer

FROM php:8.5-cli-trixie
ARG PROTOBUF_VERSION=5.36.2
ARG PROTOBUF_SHA256=f0a17c67de29df0fb0e5215a381df9b155125e1ace6252dd617bf16b4194dd5b
RUN apt-get update && apt-get install -y --no-install-recommends unzip && rm -rf /var/lib/apt/lists/* \
    && docker-php-ext-install sockets
# A proxy that re-terminates TLS (a claude.ai cloud session) hands its CA bundle in as an optional secret; on the PC
# the secret is empty and the image's own roots are used. pecl's own downloader fails behind that proxy (and the 8.6
# images ship no pecl), so the archive is fetched with curl, checked against its sha256, and built as a bundled extension.
RUN --mount=type=secret,id=ccs_ca,required=false \
    if [ -s /run/secrets/ccs_ca ]; then export CURL_CA_BUNDLE=/run/secrets/ccs_ca; fi; \
    curl -fsSL -o /tmp/protobuf.tgz "https://pecl.php.net/get/protobuf-${PROTOBUF_VERSION}.tgz" \
    && echo "${PROTOBUF_SHA256}  /tmp/protobuf.tgz" | sha256sum -c - \
    && docker-php-source extract && mkdir /usr/src/php/ext/protobuf \
    && tar -xzf /tmp/protobuf.tgz -C /usr/src/php/ext/protobuf --strip-components=1 "protobuf-${PROTOBUF_VERSION}" \
    && docker-php-ext-install protobuf && docker-php-source delete && rm /tmp/protobuf.tgz
COPY --from=rr /usr/bin/rr /usr/local/bin/rr
COPY --from=composer /usr/bin/composer /usr/local/bin/composer
WORKDIR /rr
COPY composer.json composer.lock ./
RUN --mount=type=secret,id=ccs_ca,required=false \
    if [ -s /run/secrets/ccs_ca ]; then export COMPOSER_CAFILE=/run/secrets/ccs_ca; fi; \
    composer install --no-dev --no-interaction --no-progress
COPY rr.yaml ./
CMD ["rr", "serve", "-c", "/rr/rr.yaml", "-w", "/rr"]
