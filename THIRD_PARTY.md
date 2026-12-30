# Third-party notices

GT Beyond Studio and the GT-PSP-Decomp code it uses are MITNC-1.0 (`LicenseRef-MITNC-1.0`); see
`LICENSE` and the licence texts below. Third-party components keep their own licences.

- **Node.js 22.12.0** (nodejs/node), official Linux and Windows x64 builds: MIT and the licences of
  its bundled V8, OpenSSL, ICU, zlib and other parts. The exact archives and SHA-256 hashes are in
  `tools/release/pins.env`; Node's complete `LICENSE` is reproduced below and travels as
  `NODE_LICENSE.txt`.
- **TypeScript 6.0.3** (microsoft/TypeScript), installed from the pinned npm lockfile of the
  GT-PSP-Decomp checkout used for the release: Apache-2.0. Its `LICENSE.txt` and
  `ThirdPartyNoticeText.txt` are reproduced below.
- **Tauri 2.13.1**, **tauri-plugin-updater 2.14.1**, and the other Rust crates linked into
  `gt-studio` and `gtstudio`: the licence and copyright file of every normal transitive dependency
  is reproduced below. The updater uses rustls and verifies minisign signatures.
- **WebView2Loader.dll** on Windows (Microsoft): its licence and notice are reproduced below and
  travel in `THIRD_PARTY_NOTICES.txt`. Windows otherwise uses the WebView2 Runtime already on the
  player's PC; the installer can download Microsoft's bootstrapper.
- **NSIS and its installer plugins** (Nullsoft and the Tauri NSIS plugins): the installer contains
  their unmodified runtime pieces. The NSIS copyright and licence notices are included when building
  on the pinned MinGW/NSIS toolchain.
- **AppImageKit, linuxdeploy and its GTK/AppImage plugins**: the AppImage runtime and GTK hook are
  unmodified and MIT-licensed. Their licence texts are reproduced below; the AppImage plugin is a
  build tool and is not itself shipped.
- **GT Beyond Wide and Noto Sans SC** (SIL OFL-1.1) and **Lucide Icons** (ISC): the window embeds
  the font and icon files. Their licence texts are reproduced below.
- **xatlas** (Jonathan Young, MIT, with parts of thekla_atlas and Fast-BVH) and **DejaVu Sans 2.37** (the Bitstream Vera
  and Arev licence): linked in through GT-PSP-Decomp's `carpaint`. Their licence texts are reproduced below.
- **Three.js 0.188.0** (MIT): used by the window's 3D view and linked into its frontend. Its licence
  is reproduced below.

## System libraries in the Linux AppImage

The AppImage carries WebKitGTK 4.1, GTK 3 and their dependencies, unmodified, from Ubuntu 22.04.
`LIBRARIES-x86_64-unknown-linux-gnu.txt` names every such file with its Ubuntu source package and
exact version. Each package's copyright file is also reproduced in `THIRD_PARTY_NOTICES.txt` and
travels under `usr/share/doc/` after unpacking. Source is at
`https://launchpad.net/ubuntu/+source/<source package>/<version>`.

These include LGPL and GPL-with-runtime-exception libraries (among them WebKitGTK, GTK, GLib and
the GCC runtime), Apache-2.0 libraries, and permissively licensed X11, Wayland, image, compression
and utility libraries. No GPL-only library such as libjbig is included.

**Written source offer:** for three years after a release, we will send anyone the complete
corresponding source of any LGPL or GPL library in that release, at no more than the cost of sending
it. Open an issue in the GT-Beyond-Studio repository.

## No game content

The Studio ships no disc image, game executable, extracted game data, save or copyrighted Gran
Turismo asset. It needs the player's own installed GT Beyond with its game built.
