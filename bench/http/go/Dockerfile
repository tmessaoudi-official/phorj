# The Go bench server (main.go): built with cgo for the SQLite C library, run on the same Debian as the others.
FROM golang:1.24-trixie AS build
WORKDIR /src
COPY go.mod go.sum ./
# A proxy that re-terminates TLS (a claude.ai cloud session) hands its CA bundle in as an optional secret;
# on the PC the secret is empty and the image's own roots are used.
RUN --mount=type=secret,id=ccs_ca,required=false \
    if [ -s /run/secrets/ccs_ca ]; then export SSL_CERT_FILE=/run/secrets/ccs_ca; fi; go mod download
COPY main.go ./
RUN CGO_ENABLED=1 go build -trimpath -o /http-bench-go .

FROM debian:trixie-slim
COPY --from=build /http-bench-go /http-bench-go
