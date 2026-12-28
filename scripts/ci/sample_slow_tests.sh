#!/usr/bin/env bash
# Usage: sample_slow_tests.sh DIR   macOS: until killed, save the stacks of each test process that has been
#                                   running for 30 s to DIR/PID.txt, and list those processes in DIR/processes.tsv
#
# nextest kills a test at 60 s (.config/nextest.toml) without saying where it was. A child that a test starts
# from its own executable is sampled too; the parent column says which test it belongs to.
set -u

out="$1"
mkdir -p "$out"
printf 'time (UTC)\tpid\tparent\trunning\tCPU time\tstate\tcommand\n' > "$out/processes.tsv"
while true; do
  ps -axo pid=,ppid=,etime=,time=,state=,command= |
    awk '$6 ~ /\/deps\/[^\/]+$/ && $7 == "--exact" && $3 !~ /^00:[0-2]/' |
    while read -r pid parent running cpu state command; do
      [ -e "$out/$pid.txt" ] && continue
      printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
        "$(date -u +%T)" "$pid" "$parent" "$running" "$cpu" "$state" "$command" >> "$out/processes.tsv"
      : > "$out/$pid.txt"
      # One second at 10 ms shows where it waits and hardly slows it.
      sample "$pid" 1 10 -mayDie -file "$out/$pid.txt" >> "$out/sample.log" 2>&1 &
    done
  sleep 5
done
