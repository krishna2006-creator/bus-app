#!/bin/bash
set -e

echo "================================"
echo "Rust Bus Tracking Backend - Quick Start"
echo "================================"
echo ""

if [ -z "${DATABASE_URL:-}" ]; then
    echo "ERROR: Set DATABASE_URL to a PostgreSQL connection string first."
    exit 1
fi
if [ -z "${SECRET_KEY:-}" ] || [ "${#SECRET_KEY}" -lt 32 ]; then
    echo "ERROR: Set SECRET_KEY to a random value of at least 32 characters."
    exit 1
fi

echo "Starting Rust backend on 0.0.0.0:${PORT:-8000}..."
cargo run --release
