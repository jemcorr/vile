#!/usr/bin/env bash
# Linux only. Exposes a simulated Corne as a real HID device through uhid and
# runs `vile device list`, `read` and `compare` through hidapi and hidraw,
# then reads a device that disconnects mid-read. Needs sudo for /dev/uhid.
# Written on macOS; it has not been run on Linux yet.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
fixture="$root/tests/fixtures/corne.vil"
work=$(mktemp -d)
helper_pid=

cargo build -p vile-sim --bin vile-uhid
cargo build -p vile-cli --bin vile
helper="$root/target/debug/vile-uhid"
vile="$root/target/debug/vile"

sudo modprobe uhid
test -c /dev/uhid
# Let the runner user open the hidraw node the helper creates.
echo 'SUBSYSTEM=="hidraw", KERNEL=="hidraw*", MODE="0666"' |
  sudo tee /etc/udev/rules.d/99-vile-uhid.rules >/dev/null
sudo udevadm control --reload-rules

stop_helper() {
  if [ -n "$helper_pid" ]; then
    sudo kill "$helper_pid" 2>/dev/null || true
    wait "$helper_pid" 2>/dev/null || true
    helper_pid=
    sudo udevadm settle
  fi
}
trap stop_helper EXIT

start_helper() {
  # The redirects run as the runner user on purpose: the logs stay readable.
  # shellcheck disable=SC2024
  sudo "$helper" corne-owner "$fixture" "$@" >"$work/helper.out" 2>"$work/helper.err" &
  helper_pid=$!
  for _ in $(seq 50); do
    if grep -q created "$work/helper.out" 2>/dev/null; then
      sudo udevadm settle
      if "$vile" device list | grep -q 'Corne v4'; then
        return 0
      fi
    fi
    sleep 0.2
  done
  echo "the uhid device did not appear" >&2
  cat "$work/helper.err" >&2
  return 1
}

echo "== list, read, compare"
start_helper
"$vile" device list | tee "$work/list.txt"
grep -q 'uid 5010774632021243529' "$work/list.txt"
grep -q 'no write was sent' "$work/list.txt"
"$vile" device read --output "$work/read1" | tee "$work/read.txt"
grep -q 'consistent: yes' "$work/read.txt"
cmp "$work/read1/layout.vil" "$fixture"
"$vile" device compare "$fixture" | tee "$work/compare.txt"
grep -q 'Result: equal' "$work/compare.txt"
stop_helper

echo "== disconnect while reading"
start_helper --disconnect-at 200
if "$vile" device read --output "$work/read2" >"$work/cut.txt" 2>&1; then
  echo "a read across a disconnect succeeded" >&2
  exit 1
fi
cat "$work/cut.txt"
grep -q 'no write was sent' "$work/cut.txt"
test ! -e "$work/read2/layout.vil"
test ! -e "$work/read2/snapshot.json"
stop_helper

echo "uhid checks passed"
