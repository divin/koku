set dotenv-load := false

# Default: format, lint, and check everything, then run the tests.
default: fmt lint check test

# Format the backend code.
fmt:
    cd backend && cargo fmt

# Lint the backend code (warnings are errors).
lint:
    cd backend && cargo clippy --all-targets -- -D warnings

# Type-check the backend and validate the Zola templates and JS.
check:
    cd backend && cargo check
    node --check frontend/static/js/app.js
    zola --root frontend check --skip-external-links

# Run the backend test suite (builds the frontend first).
test: frontend-build
    cd backend && cargo test

# Build the static frontend.
frontend-build:
    zola --root frontend build

# Run a local instance bound to loopback with throwaway data.
run: frontend-build
    cd backend && cargo run

# Build the container image.
docker-build:
    docker build -t koku .

# Start the containerized app.
docker-run: docker-build
    docker compose up -d --build
