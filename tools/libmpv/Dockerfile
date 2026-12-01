# The build's container: release.yml's system (Ubuntu 24.04, glibc 2.39),
# by digest, with its packages from Ubuntu's archive as it was on one day.
FROM ubuntu:24.04@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b
ARG SNAPSHOT=20261130T000000Z
RUN apt-get update -qq \
 && apt-get install -y -qq --no-install-recommends ca-certificates \
 && apt-get update -qq --snapshot "$SNAPSHOT" \
 && apt-get install -y -qq --no-install-recommends --snapshot "$SNAPSHOT" \
      gcc g++ make patch nasm ninja-build pkgconf gperf python3 python3-jinja2 \
      libpulse-dev xz-utils zstd \
 && rm -rf /var/lib/apt/lists/*
