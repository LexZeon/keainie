#!/bin/bash
# SPDX-License-Identifier: MIT
# 用法和逐笔对照见 docs/research/verifypack.md。
set -eu
cd "$(dirname "$0")/.."
exec python3 -IB tools/night-verify.py "$@"
