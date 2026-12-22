# Contributing

Thanks for helping! Bug reports, test results from different maps/game versions, translations and pull requests are
all welcome.

## Reporting a bug
Open an issue using the *Bug report* template and attach **`zombie_anymap.log`** (game folder). Say whether you were
solo or host, the map, and the game version. For crashes also attach the last lines of `brickworks.txt`.

## Pull requests
1. Fork, create a branch, and build with `bash scripts/build.sh` (see [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)); at least
   `cargo check` must pass with no warnings.
2. Keep changes focused. If you add a setting, update `Config`, `config/zombie_anymap.ini` (default must match) and
   `docs/CONFIGURATION.md`.
3. Prefer reflection (`FnCall`, `find_prop`) to hard-coded offsets and guard every read of game memory.
4. Test in game (checklist in the development guide) and describe what you tested.
5. Add a line to `CHANGELOG.md`.

## Good first contributions
- **Translate the log messages** (`ilog!`/`dlog!` strings in `src/lib.rs` are in Brazilian Portuguese) or add a
  `language=` setting.
- Use BrickRust's `warn_version_mismatch!` at engine start to log the real game version.
- Test on other 1.11.x builds and report what changes.
- A Windows-native build script (PowerShell) for people who do not use WSL.

## Code of conduct
Be kind and constructive. Harassment is not tolerated.
