# The build's container: release.yml's system (Ubuntu 24.04, glibc 2.39),
# by digest, with its packages from Ubuntu's archive as it was on one day.
FROM ubuntu:24.04@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b
ARG SNAPSHOT=20261130T000000Z
# snapshot.ubuntu.com often answers 5xx for a while: apt (2.8) retries each
# file 10 times, waiting 1, 2, 4... up to 30 s between tries, and gives up on
# a stalled connection after 30 s rather than 120. `update` runs with -q, not
# -qq, so the reason a fetch failed shows in the log.
RUN printf '%s\n' \
      'Acquire::Retries "10";' \
      'Acquire::Retries::Delay "true";' \
      'Acquire::Retries::Delay::Maximum "30";' \
      'Acquire::http::Timeout "30";' \
      'Acquire::https::Timeout "30";' \
      > /etc/apt/apt.conf.d/80retries
RUN apt-get update -q \
 && apt-get install -y -qq --no-install-recommends ca-certificates \
 && apt-get update -q --snapshot "$SNAPSHOT" \
 && apt-get install -y -qq --no-install-recommends --snapshot "$SNAPSHOT" \
      gcc g++ make patch nasm ninja-build pkgconf gperf python3 python3-jinja2 \
      libpulse-dev xz-utils zstd \
 && rm -rf /var/lib/apt/lists/*
