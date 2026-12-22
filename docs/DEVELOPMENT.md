# Development guide

## Build

The mod is a Rust `cdylib` cross-compiled to `x86_64-pc-windows-gnu`. See the README for the quick version.

```bash
sudo apt-get install gcc-mingw-w64-x86-64 git zip     # Debian/Ubuntu (WSL works too)
rustup target add x86_64-pc-windows-gnu
bash scripts/build.sh
bash scripts/package.sh
```

`scripts/build.sh` does three things:

1. Reads the BrickRust commit pinned in `Cargo.toml` and clones/checks out `build/brickrust`.
2. Builds the **loader** (`brickworks_impl`, a DLL named `brickworks.dll`) and the **proxy** (`xinput1_3`).
   The loader links against *its own import library*, which does not exist on a fresh build, and recent Cargo versions
   put build-script search paths in `release/build/deps` instead of `release/deps`; the script therefore creates an
   empty stub import library in both places for the first link, then replaces it with the real
   `libbrickworks.dll.a`.
3. Builds this crate (`cargo build --release --locked`) with that import library on the search path and copies the
   three DLLs to `dist/bin/`.

Type-checking only (no linking, no MinGW needed beyond the Rust target): `cargo check`.

### Toolchain notes
- Developed and tested with Rust 1.100 (stable); CI uses the latest stable. Older toolchains are untested.
- `.cargo/config.toml` sets the default target, so plain `cargo check/build` targets Windows.
- `Cargo.lock` is committed (it is a binary crate); update the BrickRust commit deliberately and run
  `cargo update -p brickrust`.

## Continuous integration

`.github/workflows/build.yml` runs `scripts/build.sh` and `scripts/package.sh` on `ubuntu-latest` for every push and
pull request, uploads the zip as an artifact, and publishes it as a release asset when a tag matching `v*` is pushed.

## Adding a configuration option

1. Add the field to `Config` and its default in `Config::default()` ([`src/config.rs`](../src/config.rs)).
2. Add the `match` arm in `Config::load` (use the `num!` macro for numbers, `parse_bool` for flags) and a sanity clamp
   if needed.
3. Document it in [`config/zombie_anymap.ini`](../config/zombie_anymap.ini) (it is embedded with `include_str!`).
   The default there **must** equal the Rust default.
4. Add the key to [`docs/CONFIGURATION.md`](CONFIGURATION.md).

## Calling a game function safely

Never assume a parameter layout. Use `FnCall` (named parameters from reflection) and handle `None`:

```rust
if let Some(mut f) = FnCall::new(ctrl, "K2_SetFocalPoint") {
    f.vec("FP", &point);
    f.call();
}
```

For variables use `find_prop`/`read_f32`/`write_f32`/`read_ptr`. Keep game pointers as `(ptr, GObjects index)` pairs and
check `obj_valid` before use. Always read names with `safe_name`.

## Investigating the game

Set `dump_classes=1` (and `debug_dump=1` for variables) to list every function and variable of the zombie, game
mode, controller and melee-action classes in `zombie_anymap.log`; the first vehicle seen is dumped automatically.
[`GAME_INTERNALS.md`](GAME_INTERNALS.md) records what has been learned so far.

## Manual test checklist

- Solo, a map with and a map without a navmesh: zombies spawn on the ground, chase, go around a building, swing at
  you (the health bar drops ~35% per hit), die, leave a body that disappears.
- Two players: each zombie goes for the nearest one and does not flip-flop.
- Drive a car away at speed: zombies left behind respawn ahead, to the sides.
- Sit in a car / hide behind a car: zombies go around or start hitting it.
- Walk onto a roof/boat: zombies below do not hit you through the floor.
- `perf_log`: update cost stays well under a millisecond with 10-15 zombies.

## Style

`rustfmt` defaults are welcome; keep `unsafe` blocks small and commented with the invariant they rely on; prefer
reflection over offsets; log anything surprising with `ilog!` (always) or `dlog!` (only if `debug_log=1`).
