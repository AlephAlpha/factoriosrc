bin := "./target/release/factoriosrc-tui"
gui := "./target/release/factoriosrc-egui"

# Install the dependencies
init:
    if [ ! -x "$(command -v miniserve)" ]; then cargo install miniserve; fi
    if [ ! -x "$(command -v hyperfine)" ]; then cargo install hyperfine; fi
    rustup toolchain install nightly
    rustup +nightly component add miri
    cargo +nightly miri setup

# Build the release binary
build:
    cargo build --release

# Run the release binary (TUI)
run *ARGS: build
    {{ bin }} {{ ARGS }}

# Run the GUI
gui: build
    RUST_LOG=factoriosrc_egui=DEBUG {{ gui }}

# Build the web app
web-build:
    if [ ! -x "$(command -v trunk)" ]; then cargo install trunk; fi
    cd egui && trunk build --release

# Build and serve the web app for development
web:
    if [ ! -x "$(command -v trunk)" ]; then cargo install trunk; fi
    cd egui && trunk serve --release

# Run linting and formatting checks
lint:
    cargo fmt --check
    cargo clippy -- -D warnings

# Run the local validation baseline
test:
    just lint
    cargo test --package factoriosrc-lib --no-default-features
    cargo test --all-features

# Run the tests with Miri
test-miri:
    cargo +nightly miri test test_miri

# Build and serve the documentation
doc:
    cargo doc
    cd target/doc && miniserve --index index.html

# Show the help message
help: build
    {{ bin }} --help

# Run the quick benchmark
bench: build
    hyperfine --warmup 3 '{{ bin }} new --no-tui -r B3/S23 26 8 4 -y 1 -n a'
    hyperfine --warmup 3 '{{ bin }} new --no-tui -r 3457/357/5 20 16 7 -x 3 -s D2- -n a'

# Run the canonical benchmark matrix with repeats and timeouts
bench-canonical *ARGS: build
    python3 scripts/bench.py --binary {{bin}} {{ARGS}}

# Run a short local smoke test of the benchmark harness
bench-smoke: build
    python3 scripts/bench.py --binary {{bin}} --runs 1 --timeout-cap 10 --case c1 --case c7

# Run the benchmark, comparing with rlifesrc
bench-compare: build
    hyperfine --warmup 3 '{{ bin }} new --no-tui -r B3/S23 26 8 4 -y 1 -n a' 'rlifesrc 26 8 4 0 1 --no-tui'
    hyperfine --warmup 3 '{{ bin }} new --no-tui -r 3457/357/5 20 16 7 -x 3 -s D2- -n a' 'rlifesrc 20 16 7 3 0 -s D2- -r 3457/357/5 --no-tui'
