set shell := ["bash", "-eu", "-o", "pipefail", "-c"]

# Default checks mirror the local Rust gates. Licence text generation is
# separate because cargo-about is an optional release tool.
default: check

build:
    cargo build --locked

release:
    cargo build --release --locked --no-default-features --features full

test:
    cargo nextest run --workspace --locked --all-features

test-unit:
    cargo test --lib --locked

check-gui:
    cargo clippy --workspace --all-targets --locked --no-default-features --features gui -- -D warnings
    cargo nextest run --workspace --locked --no-default-features --features gui

check-tui:
    cargo clippy --workspace --all-targets --locked --no-default-features --features tui -- -D warnings
    cargo nextest run --workspace --locked --no-default-features --features tui

check: fmt-check lint test audit

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

lint:
    cargo clippy --workspace --all-targets --all-features --locked -- -D warnings

audit:
    cargo deny check

# Generate the release appendix. The file is local build output and is ignored.
licenses:
    scripts/release/generate-licenses.sh

# Check that the release feature graph still resolves all crate licences.
licenses-check:
    @tmp="$(mktemp)"; trap 'command rm -f "$tmp"' EXIT; scripts/release/generate-licenses.sh "$tmp"

run:
    cargo run --locked

setup:
    @command -v lefthook >/dev/null 2>&1 || { echo "lefthook is missing"; exit 1; }
    @command -v gitleaks >/dev/null 2>&1 || { echo "gitleaks is missing"; exit 1; }
    lefthook install

clean:
    cargo clean
