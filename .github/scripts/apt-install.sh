#!/usr/bin/env bash
# Install apt packages on a GitHub runner without waiting hours on a slow mirror.
# Usage: bash .github/scripts/apt-install.sh <package>...
#
# The runner's first apt mirror (azure.archive.ubuntu.com) sometimes trickles at 40-70 kB/s, so
# the ~300 MB download took 1-2 hours (2026-11-24, 2026-12-04). It never stops sending, so apt's
# own timeouts do not fire. Instead each attempt has a wall-clock cap; when one fails, the next
# attempt uses the next mirror of /etc/apt/apt-mirrors.txt (archive.ubuntu.com, ...). Files that
# finished downloading stay in apt's cache, so a retry only fetches what is missing.
# Worst case: 3 x (2 min update + 8 min install) + pauses, under the step's timeout-minutes (35).
set -euo pipefail

opts=(-o Acquire::Retries=3 -o Acquire::http::Timeout=30 -o Acquire::https::Timeout=30
      -o DPkg::Lock::Timeout=120)
mirrors=/etc/apt/apt-mirrors.txt

# Drop the first mirror from the runner's mirror list, if another one is left.
next_mirror() {
  if [ -f "$mirrors" ] && [ "$(grep -c . "$mirrors")" -gt 1 ]; then
    sudo sed -i '0,/./{/./d}' "$mirrors"
    echo "Switching apt to the next mirror: $(grep -m1 . "$mirrors")"
  fi
}

attempt() {
  timeout --kill-after=10 120 sudo apt-get "${opts[@]}" update &&
    timeout --kill-after=10 480 sudo apt-get "${opts[@]}" install -y "$@"
}

for n in 1 2 3; do
  if attempt "$@"; then exit 0; fi
  if [ "$n" -lt 3 ]; then
    echo "::warning::apt attempt $n of 3 failed or took too long; retrying on another mirror"
    # Finish a package configuration the killed install may have left half done.
    sudo dpkg --configure -a || true
    next_mirror
    sleep 5
  fi
done
echo "::error::apt-get failed 3 times (each attempt capped at 2 min update + 8 min install)"
exit 1
