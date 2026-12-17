# Source this to build with the native arm64 Rust toolchain installed in
# ~/.branchdesk-arm64 (rustup, Rust 1.86.0 aarch64-apple-darwin, no PATH edits):
#   . scripts/arm64-env.sh && pnpm tauri build --bundles app
# Builds go to src-tauri/target-arm64 so the x86_64 cache in src-tauri/target stays.
export RUSTUP_HOME="$HOME/.branchdesk-arm64/rustup"
# the crate registry is the same for every architecture: share ~/.cargo's
export CARGO_HOME="$HOME/.cargo"
export PATH="$HOME/.branchdesk-arm64/cargo/bin:$PATH"
export CARGO_TARGET_DIR="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")/.." && pwd)/src-tauri/target-arm64"
