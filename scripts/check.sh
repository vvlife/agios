#!/usr/bin/env bash
# AGIOS post-build smoke test runner
set -euo pipefail

PORT="${1:-9090}"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
echo "🚀 AGIOS Build & Smoke Test"
echo "   Port: $PORT"

# Step 1: Build release
echo -e "\n📦 Building..."
cargo build --release 2>&1 | tail -3

# Step 2: Kill any existing server on the port
lsof -ti ":$PORT" 2>/dev/null | xargs kill 2>/dev/null || true
sleep 1

# Step 3: Start server
echo -e "\n🚀 Starting server on port $PORT..."
nohup "$SCRIPT_DIR/../target/release/agios" web > /tmp/agios.log 2>&1 &
SERVER_PID=$!
echo "   PID: $SERVER_PID"

# Step 4: Wait for server to be ready
sleep 3

# Step 5: Run smoke tests
echo -e "\n🔍 Running smoke tests..."
python3 "$SCRIPT_DIR/smoke_test.py" --port "$PORT" --timeout 180
RESULT=$?

# Step 6: Print server log tail on failure
if [ "$RESULT" -ne 0 ]; then
    echo -e "\n📋 Server log (last 20 lines):"
    tail -20 /tmp/agios.log
fi

echo -e "\n💡 Server: http://localhost:$PORT"
echo "   Logs: tail -f /tmp/agios.log"
exit $RESULT
