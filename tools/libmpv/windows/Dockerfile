# The Windows build's container: the Linux one, with llvm-mingw by checksum
# (Clang, LLD, mingw-w64 for UCRT, libc++; https://github.com/mstorsjo/llvm-mingw).
FROM libmpv-build
ADD --checksum=sha256:e7a15a49a2ea95e9f3d8a9d0cfabe5052a4b10fb4777cc54de5a8c27b64bb701 \
  https://github.com/mstorsjo/llvm-mingw/releases/download/20261117/llvm-mingw-20261117-ucrt-ubuntu-22.04-x86_64.tar.xz \
  /opt/llvm-mingw.tar.xz
RUN mkdir /opt/llvm-mingw \
 && tar xf /opt/llvm-mingw.tar.xz -C /opt/llvm-mingw --strip-components=1 \
      --exclude='*/aarch64-w64-mingw32' --exclude='*/armv7-w64-mingw32' \
      --exclude='*/i686-w64-mingw32' --exclude='*/python' \
 && rm /opt/llvm-mingw.tar.xz
ENV PATH=/opt/llvm-mingw/bin:$PATH
