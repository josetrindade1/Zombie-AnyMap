# Third-party notices

## BrickRust / BrickWorks — MIT

Zombie AnyMap is built on [BrickRust](https://github.com/KoT3isGood/brickrust) and its BrickWorks loader.

- The mod links against the `brickrust` and `brickworks` crates (pinned to a specific commit in `Cargo.toml`).
- The release zip bundles two binaries built from the same repository: `brickworks.dll` (the loader) and
  `xinput1_3.dll` (a proxy that makes the game load it).

The license text is in [`licenses/brickrust-LICENSE.txt`](licenses/brickrust-LICENSE.txt) (MIT, copyright holder as
published by the BrickRust project).

## Rust standard library and dependencies — MIT / Apache-2.0

The DLLs statically include the Rust standard library and BrickRust's dependencies (`libloading`, `min_hook_rs`,
`inventory`, `backtrace`, ... — see `Cargo.lock`), under their respective MIT/Apache-2.0 licenses.

## MinGW-w64 runtime

`libgcc_s_seh-1.dll` (GCC runtime, GCC Runtime Library Exception) and `libwinpthread-1.dll` (winpthreads, MIT-style)
are required by the loader and are redistributed unmodified from the MinGW-w64 toolchain used for the build.

## Brick Rigs

*Brick Rigs* and its names, assets and code belong to their respective owners. This project is a fan-made mod, is not
affiliated with or endorsed by them, and contains no game assets.
