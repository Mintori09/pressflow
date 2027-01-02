# Default recipe: list available commands
default:
    @just --list

# Run the application
run *args:
    cargo run -- {{args}}

# Build in debug mode
build:
    cargo build

# Build in release mode
build-release:
    cargo build --release

# Build with the release-fast profile
build-fast:
    cargo build --profile release-fast

# Fast view for slint
slint file="crates/ui/slint/preferences.slint" *args:
    slint-viewer -I crates/ui/slint --auto-reload {{file}} {{args}}

# Check compilation across all targets
check:
    cargo check --all-targets

# Format all code
fmt:
    cargo fmt --all

# Check code formatting without modifying files
fmt-check:
    cargo fmt --all -- --check

# Run Clippy linter with warnings treated as errors
lint member="" *args:
    cargo clippy {{ if member != "" { "-p " + member } else { "--workspace" } }} --all-targets --all-features -- -D warnings {{args}}

# Run all tests
test *args:
    SLINT_EMIT_DEBUG_INFO=1 cargo nextest run --workspace {{args}}

# Run headless Slint UI E2E tests
test-ui *args:
    SLINT_EMIT_DEBUG_INFO=1 cargo nextest run -p ui --tests {{args}}

# Run all CI checks locally (format, lint, test)
ci: fmt-check lint test

# Run security and license audits
audit:
    cargo audit
    cargo deny check

# Clean build artifacts
clean:
    cargo clean

# Build and run the daemon
daemon:
    just build
    ./target/debug/pressflow daemon

# Build and show the HUD
show:
    just build
    ./target/debug/pressflow show
