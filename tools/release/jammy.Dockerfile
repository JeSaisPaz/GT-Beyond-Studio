# Ubuntu 22.04 (glibc 2.35), the oldest system the Studio AppImage runs on.
# `build` compiles and bundles it; `run` is a clean player desktop with Xvfb and no Node.js.
FROM ubuntu:22.04 AS base
ENV DEBIAN_FRONTEND=noninteractive LANG=C.UTF-8
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates file binutils python3

FROM base AS build
RUN apt-get install -y --no-install-recommends build-essential libclang1 cmake ninja-build pkg-config curl patchelf \
    squashfs-tools xdg-utils libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libssl-dev \
    libx11-dev libxext-dev libwayland-dev libxkbcommon-dev libasound2-dev libpulse-dev libudev-dev
# The TIFF loader pulls libjbig (GPL), which the Studio neither reads nor may ship.
RUN rm /usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/2.10.0/loaders/libpixbufloader-tiff.so \
    && /usr/lib/x86_64-linux-gnu/gdk-pixbuf-2.0/gdk-pixbuf-query-loaders --update-cache

FROM base AS run
RUN apt-get install -y --no-install-recommends xvfb xauth xdotool imagemagick mesa-vulkan-drivers libvulkan1 \
    libgl1 libegl1 libgles2 libfontconfig1 libfreetype6 libharfbuzz0b libfribidi0 libx11-6 libxcb1 libasound2 \
    libstdc++6 fonts-dejavu-core util-linux
