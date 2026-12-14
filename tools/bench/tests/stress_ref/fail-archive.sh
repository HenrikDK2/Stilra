#!/bin/sh
# The archive-failure test links this executable into its private PATH.
printf 'injected archive failure\n' >&2
exit 71
