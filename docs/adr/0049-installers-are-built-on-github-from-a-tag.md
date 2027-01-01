# 0049. Installers are built on GitHub from a tag

- **Status:** accepted, replaces the part of [0022](0022-the-alpha-is-an-unsigned-installer-for-one-user.md) about where the installer is made
- **Date:** 2027-01-01

## Why a decision is needed

The app should run on Windows, Linux and macOS, and nobody has all three at hand. People who download it should be able to see that it was built from the public code.

## Decision

- **`.github/workflows/release.yml` runs `pnpm release` on each system** when a tag such as `v0.1.0-alpha.1` is pushed. The tag has to match the version in `Cargo.toml`.
- **The result is a draft.** A person looks at it and publishes it.
- **Windows:** NSIS, as before. **Linux:** deb and AppImage, built on Ubuntu 22.04, so they need glibc 2.35 or newer. **macOS:** a dmg for Apple chips.
- **Each installer gets a checksum and a build attestation,** which `gh attestation verify` checks against the repository.
- **Nothing is taken from a cache,** and every action is pinned by commit.
- **One list of licences covers all three systems.** It names a few parts that one of them does not use, and no system needs a build of its own for it.
- **The AppImage cannot be connected to a browser.** It is mounted at another path each time, so the browser would not find it again. The deb can.

## Options considered

- **Build on the computer of the project owner:** works for Windows only.
- **Publish at once:** a mistake would reach everybody before anybody looked.
- **Flatpak or Snap:** their cages get in the way of the keychain, scripts and the browser add-on.
- **A dmg for Intel too:** doubles the build, for computers that Apple no longer sells. It can come if somebody asks.

## Consequences

- An attestation says where an installer was built, not that the code is good.
- Windows and macOS still warn, because nothing is signed with a paid certificate. The dmg has only an ad-hoc signature, which Apple chips need to start a program at all.
- The AppImage contains libraries of Ubuntu, such as WebKitGTK. They get security fixes only with a new release of the app. The deb uses those of the system.
