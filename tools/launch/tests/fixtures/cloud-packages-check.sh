#!/usr/bin/env bash
# An uncached native package set; checking it must never download packages.
[[ $* = 'native --check' ]] || { echo 'unexpected package preparation' >&2; exit 2; }
exit 1
