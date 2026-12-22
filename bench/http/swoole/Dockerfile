# The Swoole bench server (php/worker-swoole.php). Swoole's newest release, 6.3.2, caps PHP at 8.5.99
# (pecl.php.net deps.6.3.2.txt; an `#error` in its headers too), so this server runs on 8.5, the transpile floor, and the others on 8.6.
FROM php:8.5-cli-trixie
ARG SWOOLE_VERSION=6.3.2
ARG SWOOLE_SHA256=c30c02e4b80047fe7b9f034672499e76239936b6ae068e648e2e90ba97ddda50
# The tarball is fetched with curl and checked against its hash, then pecl builds the local file: pecl's own
# downloader is refused by a proxy that requires HTTP/1.1 (426 Upgrade Required, a claude.ai cloud session).
# Such a proxy hands its CA bundle in as an optional secret; on the PC the secret is empty and the image's own
# roots are used. Brotli is off: the bench sends no compressed body.
# Swoole 6.3's configure requires OpenSSL's headers whatever the options say.
RUN apt-get update && apt-get install -y --no-install-recommends libssl-dev && rm -rf /var/lib/apt/lists/*
RUN --mount=type=secret,id=ccs_ca,required=false \
    if [ -s /run/secrets/ccs_ca ]; then export CURL_CA_BUNDLE=/run/secrets/ccs_ca; fi; \
    curl -fsSL -o /tmp/swoole.tgz "https://pecl.php.net/get/swoole-${SWOOLE_VERSION}.tgz" \
    && echo "${SWOOLE_SHA256}  /tmp/swoole.tgz" | sha256sum -c - \
    && pecl install -D 'enable-brotli="no"' /tmp/swoole.tgz \
    && docker-php-ext-enable swoole && php -m | grep -qx swoole && rm /tmp/swoole.tgz
