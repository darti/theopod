# Host builds and worktrees

Read before any host build or when working from a worktree.

- `.cargo/config.toml` forces the xtensa target: host builds need
  `RUSTUP_TOOLCHAIN=stable cargo <cmd> --target $(rustc +stable -vV | sed -n 's/^host: //p')`.
- In a worktree under `.claude/worktrees/`, Cargo also reads the main
  checkout's `.cargo/config.toml` and links `-Tlinkall.x` twice
  ("region 'vectors_seg' already defined"): prefix link/flash recipes with
  `RUSTFLAGS="-C link-arg=-Tlinkall.x"`.
- `just sim` / `just sim-static` run the host UI simulator (`tools/theo-sim`,
  a host crate; ADR-0034); `just sim` builds into `target/sim-live` for live
  preview.
- Select packages with `-p`, never `--workspace` or `--all-features`
  (t-228): Cargo unifies features across the packages of one invocation,
  so building theo-sim with the firmware would give its `slint` the
  firmware's `unsafe-single-threaded` (and `--all-features` would add
  `live-preview`). The `just` recipes always use `-p`; rust-analyzer's
  workspace check is analysis only and does not matter.
- Slint renderer behaviour (rotation, dirty regions) can be checked on the
  host with a scratch `std` crate using the same `slint` version and
  `renderer-software`, rendering into a buffer.
