@echo off
setlocal enabledelayedexpansion
set PORT=8000

cd /d %~dp0
if "%DATABASE_URL%"=="" (
    echo ERROR: Set DATABASE_URL to a PostgreSQL connection string before starting.
    exit /b 1
)
if "%SECRET_KEY%"=="" (
    echo ERROR: Set SECRET_KEY to a random value of at least 32 characters.
    exit /b 1
)
echo Starting Rust backend on 0.0.0.0:!PORT!...
cargo run --release
endlocal
