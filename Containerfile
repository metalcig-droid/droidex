# 오래된 배포판에서도 실행되도록 glibc 2.35(Ubuntu 22.04) 기준으로 빌드한다.
FROM docker.io/library/ubuntu:22.04
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev gcc-mingw-w64-x86-64 zip curl ca-certificates pkg-config \
 && curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain 1.100.1 \
        --target x86_64-pc-windows-gnu
ENV PATH=/root/.cargo/bin:$PATH
WORKDIR /src
