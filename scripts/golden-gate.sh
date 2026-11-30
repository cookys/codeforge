#!/usr/bin/env bash
set -euo pipefail
exec node "$(dirname "$0")/contrast-check.js" --exemptions "$(dirname "$0")/contrast-exemptions.json" "$@"
