# The build's container: release.yml's system (Ubuntu 24.04, glibc 2.39),
# by digest, with the packages packages.txt pins by SHA-256 (packages.sh).
# build.sh fetches and checks them and gives their folder as the context; the
# image is built with no network, so nothing else can get in.
FROM ubuntu:24.04@sha256:562111b88caa79c71391c0c4d3c2114a7d5c35915c20561fd893cb1e07929e6b
RUN --mount=type=bind,target=/debs \
    apt-get install -y -q --no-install-recommends /debs/*.deb
