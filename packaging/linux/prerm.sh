#!/bin/sh
# On removal (deb "remove", rpm "0"), not on upgrade: stops and removes the
# receive service `qconvoy service install` set up; its settings, key and
# landing directory stay.
case "$1" in
remove | 0) /opt/qconvoy/qconvoy service remove || true ;;
esac
