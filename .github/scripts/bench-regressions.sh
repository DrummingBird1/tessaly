#!/usr/bin/env bash
# Reads criterion output (compared against a baseline) on stdin. Prints a
# GitHub warning annotation for every benchmark that regressed and writes a
# summary table to $GITHUB_STEP_SUMMARY when it is set. Never fails: shared
# CI runners are too noisy for a hard gate.
set -euo pipefail

awk '
  # A line that does not start with a space names a benchmark; the time may
  # follow on the same line or the next.
  /^[^ ]/ && !/^(Benchmarking|Found|Gnuplot|WARNING|Running|  )/ {
    name = $0
    sub(/ +time:.*/, "", name)
  }
  /time:/ { time = $0; sub(/.*time: +/, "", time) }
  /change:/ { change = $0; sub(/.*change: +/, "", change) }
  /Performance has regressed/ {
    printf "::warning title=Benchmark regressed::%s: %s (time %s)\n", name, change, time
    rows = rows sprintf("| %s | %s | %s | regressed |\n", name, time, change)
  }
  /Performance has improved/ { rows = rows sprintf("| %s | %s | %s | improved |\n", name, time, change) }
  /No change in performance/ { rows = rows sprintf("| %s | %s | %s | |\n", name, time, change) }
  END {
    summary = ENVIRON["GITHUB_STEP_SUMMARY"]
    if (summary != "" && rows != "") {
      print "## Benchmarks against the base branch\n" >> summary
      print "| Benchmark | Time | Change | |\n| --- | --- | --- | --- |" >> summary
      printf "%s", rows >> summary
    }
  }
'
