#!/bin/bash
# Start the Rust Calculator Server
# Usage: ./start-server.sh [port]

PORT=${1:-9999}
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

echo "Starting Rust Calculator Server on port $PORT..."

# Build if needed
cd "$SCRIPT_DIR"
cargo build --release 2>/dev/null || cargo build

# Run the server
"$SCRIPT_DIR/target/release/calculator" server "127.0.0.1:$PORT" 2>/dev/null || \
"$SCRIPT_DIR/target/debug/calculator" server "127.0.0.1:$PORT"
